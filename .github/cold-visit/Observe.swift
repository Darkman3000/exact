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

  private struct Drag {
    let start: [Double]
    let end: [Double]

    static func up(_ x: Double) -> Drag {
      Drag(start: [x, 502], end: [x, 285])
    }
  }

  @MainActor private func drag(_ app: XCUIApplication, _ path: Drag, _ speed: Double) {
    func fixed(_ xy: [Double]) -> CGPoint {
      CGPoint(x: xy[0], y: xy[1]).applying(transform)
    }
    let from = fixed(path.start)
    let to = fixed(path.end)
    mark("press", [
      "app": app.label, "from": path.start, "to": path.end, "speed": speed,
      "screen": [from.x, from.y, to.x, to.y], "display": display,
    ])
    let outcome = Synthesizer.drag(
      from: from, to: to, press: 0, velocity: speed, hold: 0, display: display, bounds: panel)
    mark("lift", ["result": "\(outcome)"])
    XCTAssertTrue(outcome == .injected)
  }

  @MainActor func testFirstWindow() {
    let app = XCUIApplication(bundleIdentifier: "org.example.measureturn")
    app.launch()
    let posed = NSPredicate(format: "identifier CONTAINS %@ AND NOT (identifier BEGINSWITH %@)",
      "-held-", "0-")
    let panel = app.staticTexts.matching(posed).firstMatch
    let found = panel.waitForExistence(timeout: 20)
    sample(app, "first-window")
    XCTAssertTrue(found)
    if found { mark("panel", ["reading": panel.label, "pose": panel.identifier]) }
  }

  private var transform = CGAffineTransform.identity
  private var screen: XCUIScreen?
  private var display = -1
  private let panel = CGSize(width: 669, height: 951)

  private struct Pose: Decodable {
    let points: [[CGFloat]]
    let panel: [CGFloat]
    let display: [CGFloat]
    let safe: [CGFloat]
    let scene: Int
    let held: Int

    var size: CGSize { CGSize(width: panel[0], height: panel[1]) }
    var middle: Drag {
      let x = (size.width + safe[1] - safe[3]) * 0.5
      return .up(Double(x.rounded()))
    }

    var margin: Drag? {
      if safe[3] > 30 { return .up(Double((size.width - safe[3] / 2).rounded())) }
      if safe[1] > 30 { return .up(Double((safe[1] / 2).rounded())) }
      return nil
    }

    func transform() -> CGAffineTransform {
      let p = points.map { CGPoint(x: $0[0], y: $0[1]) }
      let t = CGAffineTransform(
        a: p[1].x - p[0].x, b: p[1].y - p[0].y,
        c: p[2].x - p[0].x, d: p[2].y - p[0].y, tx: p[0].x, ty: p[0].y)
      XCTAssertEqual(CGPoint(x: panel[0], y: panel[1]).applying(t), p[3])
      return t
    }
  }

  @MainActor private func pose(_ label: XCUIElement) throws -> Pose {
    let json = try XCTUnwrap(label.value as? String)
    let data = Data(json.utf8)
    mark("pose", try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any]))
    let value = try JSONDecoder().decode(Pose.self, from: data)
    XCTAssertEqual(value.panel.sorted(), [669, 951])
    XCTAssertEqual(value.display.sorted(), [669, 951])
    XCTAssertEqual(value.safe.count, 4)
    XCTAssertEqual(value.points.count, 4)
    XCTAssertTrue(value.points.allSatisfy { $0.count == 2 })
    return value
  }

  @MainActor private func gauge() throws -> (XCUIApplication, XCUIElement) {
    let app = XCUIApplication(bundleIdentifier: "org.example.measureturn")
    if app.state != .runningForeground { app.activate() }
    let posed = "\(UIInterfaceOrientation.landscapeLeft.rawValue)-951-669-right-84-held-"
    let match = NSPredicate(format: "identifier BEGINSWITH %@", posed)
    let readout = app.staticTexts.matching(match).firstMatch
    XCTAssertTrue(readout.waitForExistence(timeout: 20), app.debugDescription)
    let window = try pose(readout)
    XCTAssertEqual(window.safe.last, 84)
    XCTAssertEqual(window.panel, [951, 669])
    transform = window.transform()
    mark("screens", [
      "sizes": XCUIScreen.screens.map { NSCoder.string(for: $0.screenshot().image.size) }
    ])
    display = try XCTUnwrap(Displays.showing(panel))
    let choices = XCUIScreen.screens.filter { screen in
      let object = screen as NSObject
      return object.responds(to: NSSelectorFromString("displayID"))
        && object.value(forKey: "displayID") as? Int == display
    }
    XCTAssertEqual(choices.count, 1)
    screen = try XCTUnwrap(choices.first)
    sample(app, "ready")
    return (app, app.staticTexts["last-touch"])
  }

  @MainActor private func measured(
    _ path: Drag, _ speed: Double, on pad: (XCUIApplication, XCUIElement)
  ) throws -> Double? {
    let (app, note) = pad
    let last = note.label
    drag(app, path, speed)
    let changed = XCTNSPredicateExpectation(
      predicate: NSPredicate(format: "label != %@", last), object: note)
    _ = XCTWaiter.wait(for: [changed], timeout: 2)
    let result = note.label
    guard result != last else {
      mark("no-touch")
      return nil
    }
    let data = try JSONSerialization.jsonObject(with: Data(result.utf8))
    let sample = try XCTUnwrap(data as? [String: Any])
    mark("touch", sample)
    func same(_ key: String, _ target: [Double]) -> Bool {
      guard let at = sample[key] as? [Double], at.count == 2 else { return false }
      return abs(at[0] - target[0]) < 2 && abs(at[1] - target[1]) < 2
    }
    if same("from", path.start), same("to", path.end),
      let duration = sample["moving"] as? Double, duration > 0
    {
      return duration
    }
    return nil
  }

  @MainActor private func matchSpeed(on pad: (XCUIApplication, XCUIElement)) throws -> Double {
    var speed = 217 / 0.58
    var closest = Double.infinity
    var best = speed
    for _ in 0..<4 {
      let time = try XCTUnwrap(measured(.up(690), speed, on: pad))
      let miss = abs(time - 0.58)
      if miss < closest {
        best = speed
        closest = miss
      }
      if miss < 1 / 60.0 { break }
      speed *= time / 0.58
    }
    mark("nearest-speed", ["chosen": best, "error": closest])
    return best
  }

  @MainActor private func sample(_ app: XCUIApplication, _ name: String) {
    mark(name)
    let image = screen?.screenshot() ?? app.screenshot()
    save(name, XCTAttachment(screenshot: image))
    save("tree-" + name, XCTAttachment(string: app.debugDescription))
    mark(name + "-end")
  }

  @MainActor private func visit(
    _ name: String, _ path: Drag, _ speed: Double
  ) {
    let app = XCUIApplication(bundleIdentifier: "com.example.rail")
    mark("open", ["case": name])
    app.launch()
    defer {
      app.terminate()
      XCTAssertTrue(app.wait(for: .notRunning, timeout: 10))
    }
    let zero = app.staticTexts["Row 0"]
    XCTAssertTrue(zero.waitForExistence(timeout: 20))
    let size = CGSize(width: 951, height: 669)
    let window = app.windows.firstMatch
    let settled = window.wait(for: \.frame.size, toEqual: size, timeout: 10)
    mark("size", ["settled": settled, "window": NSCoder.string(for: window.frame)])
    sample(app, name + "-opened")
    XCTAssertEqual(window.frame.size, size)
    let row = app.staticTexts["Row 6"]
    let first = row.frame.midY
    drag(app, path, speed)
    if name == "rows" {
      let after = row.frame.midY
      mark("row-six", ["before": first, "after": after])
      XCTAssertLessThan(after, first)
    }
    sample(app, name + "-lifted")
    drag(app, .up(690), speed)
    sample(app, name + "-control")
  }

  @MainActor private func rotate(_ name: String) {
    mark("rotate", ["device": name])
    XCTAssertEqual(name.withCString { setDuoTestPose($0) }, 0)
  }

  @MainActor private func calibrate(
    _ name: String, _ speed: Double, _ pad: (XCUIApplication, XCUIElement)
  ) throws -> Pose {
    let all = pad.0.staticTexts.matching(NSPredicate(format: "identifier CONTAINS '-held-'"))
    let old = try pose(all.firstMatch).held
    let other = NSPredicate(format: "NOT (identifier ENDSWITH %@)", "-held-\(old)")
    rotate(name)
    let label = all.matching(other).firstMatch
    XCTAssertTrue(label.waitForExistence(timeout: 20), pad.0.debugDescription)
    // A device event can arrive before the window finishes turning.
    let deadline = Date().addingTimeInterval(8)
    var value = try pose(label)
    while Date() < deadline {
      Thread.sleep(forTimeInterval: 0.65)
      let next = try pose(label)
      if next.points == value.points, next.safe == value.safe,
        pad.0.windows.firstMatch.frame.size == value.size
      {
        transform = next.transform()
        sample(pad.0, "map-" + name)
        _ = try XCTUnwrap(measured(next.middle, speed, on: pad))
        if let margin = next.margin { _ = try measured(margin, speed, on: pad) }
        return next
      }
      value = next
    }
    XCTFail("Window did not settle after turning to " + name)
    return value
  }

  @MainActor private func readAfterTurning(
    _ app: XCUIApplication, to name: String, as pose: Pose, _ speed: Double, _ step: String
  ) {
    rotate(name)
    let window = app.windows.firstMatch
    XCTAssertTrue(window.wait(for: \.frame.size, toEqual: pose.size, timeout: 20), app.debugDescription)
    transform = pose.transform()
    sample(app, step + "-turned")
    if let margin = pose.margin {
      drag(app, margin, speed)
      sample(app, step + "-margin")
    }
    // Pull down before each inside drag so the bottom of the list can't
    // make a working scroller look stuck.
    let path = pose.middle
    drag(app, Drag(start: path.end, end: path.start), speed)
    sample(app, step + "-down")
    drag(app, path, speed)
    sample(app, step + "-up")
  }

  @MainActor func testRotateAfterScrolling() throws {
    continueAfterFailure = false
    let pad = try gauge()
    let speed = try matchSpeed(on: pad)
    defer { rotate("portrait") }
    let other = [
      ("landscape-left", try calibrate("landscape-left", speed, pad)),
      ("landscape-right", try calibrate("landscape-right", speed, pad)),
    ]
    let upright = other.first { $0.1.scene == UIInterfaceOrientation.portrait.rawValue }
    let tall = try XCTUnwrap(
      upright ?? other.first { $0.1.size.width == 669 }, pad.0.debugDescription)
    XCTAssertEqual(tall.1.panel, [669, 951])
    let wide = try calibrate("portrait", speed, pad)
    XCTAssertEqual(wide.panel, [951, 669])
    let app = XCUIApplication(bundleIdentifier: "com.example.rail")
    app.launch()
    defer { app.terminate() }
    XCTAssertTrue(app.staticTexts["Row 0"].waitForExistence(timeout: 20))
    readAfterTurning(app, to: "portrait", as: wide, speed, "start")
    readAfterTurning(app, to: tall.0, as: tall.1, speed, "tall")
    readAfterTurning(app, to: "portrait", as: wide, speed, "returned")
  }

  @MainActor func testReadAlongTheEdge() throws {
    continueAfterFailure = false
    let speed = try matchSpeed(on: gauge())
    visit("rows", .up(690), speed)
  }

  @MainActor func testWhereTheListAnswers() throws {
    continueAfterFailure = false
    let pad = try gauge()
    let speed = try matchSpeed(on: pad)
    let checks: [(String, Drag)] = [
      ("beside", .up(872)), ("middle", .up(905)), ("edge", .up(946)),
      ("across", Drag(start: [690, 502], end: [473, 502])),
    ]
    for (name, path) in checks {
      mark("check-surface", ["case": name])
      _ = try measured(path, speed, on: pad)
    }
    for (name, path) in checks { visit(name, path, speed) }
  }
}
