import UIKit
import Vision
import XCTest

@MainActor
final class Preview: XCTestCase {
  func testDelete() throws { try visit("empty") }
  func testTap() throws { try visit("tap") }

  private func visit(_ name: String) throws {
    let app = XCUIApplication(bundleIdentifier: "org.example." + name)
    if let path = ProcessInfo.processInfo.environment["ROW_PROBE"] {
      app.launchEnvironment["DYLD_INSERT_LIBRARIES"] = path
    }
    func gesture(_ target: XCUICoordinate, _ action: String, hold: Bool = false) {
      let point = target.screenPoint
      func time() -> TimeInterval { ProcessInfo.processInfo.systemUptime }
      let before = time(), wall = Date().timeIntervalSince1970, start = time()
      if hold { target.press(forDuration: 1) } else { target.tap() }
      print("Gesture \(action) \(before) \(wall) \(start) \(time()) \(point.x) \(point.y)")
    }
    app.launch()
    defer { app.terminate() }
    let frame = app.frame
    XCTAssertLessThan(frame.width, frame.height)
    print("Deleting \(name) in \(frame)")
    for turn in ["First", "Again"] {
      let menu = name == "empty"
      if menu && turn == "Again" {
        gesture(try read(app, "Long press me", as: "New-row"), "Open-to-cancel", hold: true)
        try read(app, "Delete", as: "Before-cancel")
        gesture(app.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.92)), "Cancel")
      }
      gesture(try read(app, "Long press me", as: turn), turn, hold: menu)
      if menu { gesture(try read(app, "Delete", as: turn + "-menu"), turn + "-delete") }
      gesture(try read(app, "Add an item", as: turn + "-empty"), turn + "-add")
    }
    try read(app, "Long press me", as: "Restored")
  }

  private struct Missing: Error { let text: String }

  // Locate rendered words, or a single visible element with the same label.
  // Keep the frame so a reviewer can check the pixels in either case.
  @discardableResult private func read(
    _ app: XCUIApplication, _ word: String, as name: String, excluding: String? = nil, exact: Bool = false
  ) throws -> XCUICoordinate {
    let end = ProcessInfo.processInfo.systemUptime + 15
    while true {
      let screen = app.screenshot()
      let request = VNRecognizeTextRequest()
      request.recognitionLevel = .accurate
      var reason: Error?
      do {
        try VNImageRequestHandler(data: screen.pngRepresentation, options: [:]).perform([request])
      } catch {
        reason = error
      }
      let lines = request.results ?? []
      func matches(_ value: String) -> [VNRecognizedTextObservation] {
        lines.filter {
          guard let text = $0.topCandidates(1).first?.string else { return false }
          if exact { return text.localizedCaseInsensitiveCompare(value) == .orderedSame }
          return text.localizedCaseInsensitiveContains(value)
        }
      }
      let found = matches(word)
      func visible(_ label: String) -> [XCUIElement] {
        let exact = NSPredicate(format: "label ==[c] %@", label)
        return app.descendants(matching: .any).matching(exact).allElementsBoundByIndex.filter { $0.isHittable }
      }
      let excluded = excluding.map { !matches($0).isEmpty || !visible($0).isEmpty } ?? false
      let labels = found.isEmpty ? visible(word) : []
      let ready = !excluded && (found.count == 1 || labels.count == 1)
      if ready || ProcessInfo.processInfo.systemUptime >= end {
        let attachment = XCTAttachment(screenshot: screen)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        for line in lines {
          print("\(name) \(line.boundingBox) \(line.topCandidates(1).first?.string ?? "")")
        }
        guard ready else {
          print("Vision error \(String(describing: reason))")
          print(app.debugDescription)
          throw Missing(text: word)
        }
        if let element = labels.first {
          print("\(name) visible label \(word), Vision error \(String(describing: reason))")
          return element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        }
        let box = found[0].boundingBox
        let target = app.coordinate(withNormalizedOffset: CGVector(dx: box.midX, dy: 1 - box.midY))
        print("\(name) \(word) at \(target.screenPoint)")
        return target
      }
      Thread.sleep(forTimeInterval: 0.25)
    }
  }
}
