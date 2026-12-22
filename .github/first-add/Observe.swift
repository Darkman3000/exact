import UIKit
import XCTest

final class Observe: XCTestCase {
  private var events = [[String: Any]]()

  override func tearDownWithError() throws {
    let data = try JSONSerialization.data(withJSONObject: events, options: .prettyPrinted)
    save("events", XCTAttachment(data: data, uniformTypeIdentifier: "public.json"))
  }

  private func save(_ name: String, _ file: XCTAttachment) {
    file.name = name
    file.lifetime = .keepAlways
    add(file)
  }

  private func mark(_ step: String, _ facts: [String: Any] = [:]) {
    events.append([
      "step": step, "at": Date().timeIntervalSince1970,
      "uptime": ProcessInfo.processInfo.systemUptime, "facts": facts,
    ])
  }

  private let panel = CGSize(width: 466, height: 678)
  private var display = -1
  private var screen: XCUIScreen!

  @MainActor private func tap(_ point: CGPoint) {
    mark("will touch", ["display": display, "x": point.x, "y": point.y])
    let result = Synthesizer.tap([point], display: display, bounds: panel)
    mark("touched", ["result": "\(result)"])
    XCTAssertTrue(result == .injected)
  }

  @MainActor private func photo(_ name: String) throws {
    mark("camera", ["name": name])
    let shot = screen.screenshot()
    let pixels = try XCTUnwrap(shot.image.cgImage)
    XCTAssertEqual(pixels.width, 1398)
    XCTAssertEqual(pixels.height, 2034)
    save(name, XCTAttachment(screenshot: shot))
    mark("photo", ["name": name])
  }

  @MainActor private func calibrate() throws {
    let gauge = XCUIApplication(bundleIdentifier: "org.example.measureturn")
    gauge.launch()
    let id = UIInterfaceOrientation.portrait.rawValue
    let label = NSPredicate(format: "identifier MATCHES %@", "\(id)-.*-held-.*")
    let size = gauge.staticTexts.matching(label).firstMatch
    XCTAssertTrue(size.waitForExistence(timeout: 40), gauge.debugDescription)
    let text = try XCTUnwrap(size.value as? String)
    let pose = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
    mark("calibrate", pose)
    XCTAssertEqual(pose["scene"] as? Int, id)
    XCTAssertEqual(pose["display"] as? [Int], [466, 678])
    XCTAssertEqual(Displays.showing(panel), display)
    try photo("calibration")
    let points = try XCTUnwrap(pose["points"] as? [[Double]])
    XCTAssertTrue(points.count == 4 && points.allSatisfy { $0.count == 2 })
    let test = CGPoint(x: points[0][0] + 141, y: points[0][1] + 376)
    let note = gauge.staticTexts["last-touch"]
    tap(test)
    let changed = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", "ended"), object: note)
    XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 10), .completed)
    let touch = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(note.label.utf8)) as? [String: Any])
    mark("received", touch)
    let local = try XCTUnwrap(touch["to"] as? [Double])
    XCTAssertEqual(local.count, 2)
    XCTAssertEqual(local[0], 141, accuracy: 0.5)
    XCTAssertEqual(local[1], 376, accuracy: 0.5)
    gauge.terminate()
  }

  @MainActor private func read(_ app: XCUIApplication, _ name: String, _ labels: [String]) throws -> CGPoint {
    let end = ProcessInfo.processInfo.systemUptime + 40
    let area = CGRect(origin: .zero, size: panel)
    while true {
      var rows = [[String: Any]]()
      var rects = [String: [CGRect]]()
      func walk(_ node: any XCUIElementSnapshot, parent: Int) {
        let r = node.frame
        let i = rows.count
        rows.append([
          "parent": parent, "id": node.identifier, "text": node.label, "type": node.elementType.rawValue,
          "navigation": node.elementType == .navigationBar, "toolbar": node.elementType == .toolbar,
          "frame": [r.minX, r.minY, r.width, r.height],
        ])
        if labels.contains(node.label) && !r.isEmpty && area.contains(r) {
          rects[node.label, default: []].append(r)
        }
        for child in node.children { walk(child, parent: i) }
      }

      let start = ProcessInfo.processInfo.systemUptime
      walk(try app.snapshot(), parent: -1)
      if !labels.allSatisfy({ rects[$0] != nil }) {
        walk(try XCUIApplication(bundleIdentifier: "com.apple.springboard").snapshot(), parent: -1)
      }
      if labels.allSatisfy({ rects[$0] != nil }) || ProcessInfo.processInfo.systemUptime >= end {
        mark("found", ["name": name, "start": start, "labels": labels, "rows": rows])
        try photo(name)
        XCTAssertTrue(labels.allSatisfy { rects[$0] != nil }, name)
        let candidates = try XCTUnwrap(rects[labels[0]])
        let r = try XCTUnwrap(candidates.min(by: { $0.width * $0.height < $1.width * $1.height }))
        let at = CGPoint(x: r.midX, y: r.midY)
        XCTAssertTrue(candidates.allSatisfy { $0.contains(at) }, "Ambiguous label")
        mark("aim", ["name": name, "x": at.x, "y": at.y])
        return at
      }
      Thread.sleep(forTimeInterval: 0.2)
    }
  }

  @MainActor func testAdd() throws {
    continueAfterFailure = false
    try addTwoNotes()
    try calibrate()
    mark("checked the display")
  }

  @MainActor private func addTwoNotes() throws {
    let env = ProcessInfo.processInfo.environment
    let bundle = try XCTUnwrap(env["NOTES_BUNDLE"])
    let tabs = try XCTUnwrap(env["NOTES_CASE"]).hasPrefix("tabs-")
    let app = XCUIApplication(bundleIdentifier: bundle)
    XCTAssertEqual(app.state, .notRunning)
    mark("launch", ["bundle": bundle, "case": env["NOTES_CASE"] ?? ""])
    app.launch()
    mark("launched")
    defer { app.terminate() }
    display = try XCTUnwrap(Displays.showing(panel))
    let screens = XCUIScreen.screens.filter {
      let object = $0 as NSObject
      return object.responds(to: NSSelectorFromString("displayID"))
        && object.value(forKey: "displayID") as? Int == display
    }
    XCTAssertEqual(screens.count, 1)
    screen = try XCTUnwrap(screens.first)
    mark("cover", ["display": display])
    tap(try read(app, "first", ["Add", "No notes yet"]))
    tap(try read(app, "choices", ["New note"]))
    var add = try read(app, "one", ["Add", "1 note"])
    if tabs {
      tap(try read(app, "today", ["Archive", "1 note"]))
      add = try read(app, "archive", ["Add", "1 note"])
    }
    tap(add)
    tap(try read(app, "choices-again", ["New note"]))
    _ = try read(app, "two", ["Add", "2 notes"])
    mark("finished")
  }
}
