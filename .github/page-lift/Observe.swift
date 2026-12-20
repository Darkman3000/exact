import UIKit
import Vision
import XCTest

@MainActor
final class Preview: XCTestCase {
  func testSingle() throws { try visit("rows", "lunch") }
  func testActive() throws { try visit("rows", "active back") }
  func testOpacity() throws { try visit("rows", "press opacity") }
  func testPlain() throws { try visit("rows", "three") }
  func testFlatActive() throws { try visit("flat", "active back") }
  func testFlatOpacity() throws { try visit("flat", "press opacity") }
  func testFlatPlain() throws { try visit("flat", "three") }

  func testSheet() throws { try visit("sheet", "active back") }
  func testFlow() throws { try visit("viewless", "press opacity") }

  func testDrag() throws {
    let app = XCUIApplication(bundleIdentifier: "org.example.drag")
    app.launch()
    defer { app.terminate() }
    try read(app, "Marks 0 Aimed 0", as: "Before drag")
    let blank = app.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.90))
    try read(app, "active back", as: "Source").press(forDuration: 0.5, thenDragTo: blank)
    try read(app, "Marks 1 Aimed 1", as: "Drag ended", excluding: "Open Entry")
    try read(app, "active back", as: "After drag").tap()
    try read(app, "Detail page", as: "Destination")
  }

  func testButtonPush() throws {
    let app = XCUIApplication(bundleIdentifier: "org.example.buttons")
    app.launch()
    defer { app.terminate() }
    try read(app, "active back", as: "Button").tap()
    try read(app, "Detail page", as: "Destination")
  }

  func testToolbar() throws {
    let app = XCUIApplication(bundleIdentifier: "org.example.bars")
    app.launch()
    defer { app.terminate() }
    try read(app, "Marks 0 Aimed 0", as: "Initial")
    try read(app, "More", as: "Toolbar", exact: true).tap()
    try read(app, "Mark", as: "Choice", exact: true).tap()
    try read(app, "Marks 1 Aimed 0", as: "Marked", excluding: "Mark", exact: true)
    try read(app, "active back", as: "Button").tap()
    try read(app, "Detail page", as: "Destination")
  }

  func testHello() throws {
    let app = XCUIApplication(bundleIdentifier: "com.exact.hello")
    app.launch()
    defer { app.terminate() }
    try read(app, "Hello world", as: "Hello")
  }

  private func visit(_ name: String, _ row: String) throws {
    let app = XCUIApplication(bundleIdentifier: "org.example." + name)
    if let contrast = ProcessInfo.processInfo.environment["MEAL_CONTRAST"] {
      app.launchEnvironment["MEAL_CONTRAST"] = contrast
    }
    if row == "lunch" { app.launchEnvironment["ONLY_MEAL"] = "1" }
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
    print("Preview \(name) \(row) in \(frame)")
    if name == "sheet" { try read(app, "Open sheet", as: "Open sheet").tap() }
    // First cancel the menu. A long press must leave the route and mark count alone.
    try read(app, "Marks 0 Aimed 0", as: "Initial")
    gesture(try read(app, row, as: "Before"), "Before", hold: true)
    let actions = try read(app, "Open Entry", as: "Menu")
    let corner = app.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.92))
    print("Cancel at \(corner.screenPoint), action at \(actions.screenPoint)")
    gesture(corner, "Cancel")
    try read(app, "Marks 0 Aimed 1", as: "Cancelled", excluding: "Open Entry")

    // Then invoke a menu item and check that an ordinary tap still follows the link.
    gesture(try read(app, row, as: "Restored"), "Restored", hold: true)
    gesture(try read(app, "Open Entry", as: "Reopened"), "Reopened")
    try read(app, "Marks 1 Aimed 2", as: "Marked", excluding: "Open Entry")
    if name == "sheet" {
      let siblings = app.buttons.matching(NSPredicate(format: "label = 'Save place'"))
      XCTAssertEqual(siblings.count, 3)
      siblings.firstMatch.tap()
      try read(app, "Marks 2 Aimed 2", as: "Pressed sibling")
      try read(app, "Close sheet", as: "Close sheet").tap()
      try read(app, "Mountains", as: "Destination", excluding: "Close sheet")
    } else {
      let label = try read(app, row, as: "With dot")
      gesture(try neighbour(app, leftOf: label), "Sibling")
      try read(app, "Marks 2 Aimed 2", as: "Pressed sibling")
      gesture(try read(app, row, as: "Link"), "Link")
      try read(app, "Detail page", as: "Destination")
    }
  }

  private func neighbour(_ app: XCUIApplication, leftOf label: XCUICoordinate) throws
    -> XCUICoordinate
  {
    let shot = app.screenshot()
    let mark = XCTAttachment(screenshot: shot)
    mark.name = "Dot"
    mark.lifetime = .keepAlways
    add(mark)
    let image = try XCTUnwrap(UIImage(data: shot.pngRepresentation))
    let png = try XCTUnwrap(image.cgImage)
    let (w, h, frame) = (png.width, png.height, app.frame)
    let scale = CGFloat(w) / frame.width
    guard image.imageOrientation == .up, scale.isFinite, (1...4).contains(scale),
      scale * frame.height == CGFloat(h)
    else { throw Missing(text: "unmapped screenshot") }
    let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
    var box = CGRect.null
    var red = 0
    var bytes = [UInt8](repeating: 0, count: w * h * 4)
    let x = label.screenPoint.x - frame.minX
    let y = label.screenPoint.y - frame.minY
    guard 0 < x, x < frame.width, 0 < y, y < frame.height else { throw Missing(text: "row") }
    try bytes.withUnsafeMutableBytes { pixels in
      let ctx = try XCTUnwrap(CGContext(
        data: pixels.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
        space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue))
      ctx.draw(png, in: CGRect(x: 0, y: 0, width: w, height: h))
      let right = min(Int(scale * x), w / 2)
      let lo = max(0, Int(scale * (y - 30)))
      let hi = min(h, Int(scale * (y + 30)))
      for j in lo..<hi {
        for i in 0..<right {
          let p = 4 * (w * j + i)
          if pixels[p] > 165 && pixels[p + 1] < 100 && pixels[p + 2] < 100 {
            box = box.union(CGRect(x: i, y: j, width: 1, height: 1))
            red += 1
          }
        }
      }
    }
    let dot = box.applying(CGAffineTransform(scaleX: 1 / scale, y: 1 / scale))
    guard !box.isNull, (4...28).contains(dot.width), abs(dot.width - dot.height) <= 2,
      CGFloat(red) > 0.5 * box.width * box.height
    else { throw Missing(text: "one red dot at the row") }
    print("Dot \(dot) from \(red) pixels at \(scale)x")
    return app.coordinate(withNormalizedOffset: .zero).withOffset(
      CGVector(dx: dot.midX, dy: dot.midY))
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
