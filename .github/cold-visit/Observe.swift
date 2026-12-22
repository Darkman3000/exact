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
    let zero = app.coordinate(withNormalizedOffset: .zero)
    @MainActor func point(_ xy: [Double]) -> XCUICoordinate {
      zero.withOffset(CGVector(dx: xy[0], dy: xy[1]))
    }
    mark("press", ["from": path.start, "to": path.end, "speed": speed])
    point(path.start).press(
      forDuration: 0, thenDragTo: point(path.end),
      withVelocity: XCUIGestureVelocity(CGFloat(speed)),
      thenHoldForDuration: 0)
    mark("lift")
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

  private var wide = UIDeviceOrientation.portrait
  private var tall = UIDeviceOrientation.landscapeLeft

  @MainActor private func gauge() throws -> (XCUIApplication, XCUIElement) {
    let app = XCUIApplication(bundleIdentifier: "org.example.measureturn")
    app.launch()
    let poses: [UIDeviceOrientation] = [
      .landscapeLeft, .landscapeRight, .portrait, .portraitUpsideDown,
    ]
    let id = "\(UIInterfaceOrientation.landscapeLeft.rawValue)-951-669-right-84"
    // Measure which way to hold this panel in each interface orientation.
    @MainActor func turn(_ first: UIDeviceOrientation, to target: String) -> UIDeviceOrientation? {
      for pose in [first] + poses.filter({ $0 != first }) + [first] {
        let reading = app.staticTexts["\(target)-held-\(pose.rawValue)"]
        XCUIDevice.shared.orientation = pose
        let matched = reading.waitForExistence(timeout: 4)
        sample(app, "\(target)-\(pose.rawValue)")
        mark("turn", ["device": pose.rawValue, "target": target, "matched": matched])
        if matched && reading.exists {
          mark("gauge", ["reading": reading.label])
          return pose
        }
      }
      return nil
    }
    tall = try XCTUnwrap(turn(tall, to: "\(UIInterfaceOrientation.portrait.rawValue)-669-951"))
    wide = try XCTUnwrap(turn(wide, to: id))
    return (app, app.staticTexts["last-touch"])
  }

  @MainActor private func measured(
    _ path: Drag, _ speed: Double, on pad: (XCUIApplication, XCUIElement)
  ) throws -> Double? {
    let (app, note) = pad
    let last = note.label
    drag(app, path, speed)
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
    save(name, XCTAttachment(screenshot: app.screenshot()))
    save("tree-" + name, XCTAttachment(string: app.debugDescription))
    mark(name + "-end")
  }

  @MainActor private func visit(
    _ name: String, _ path: Drag, _ speed: Double, checkRotation: Bool = false
  ) {
    let app = XCUIApplication(bundleIdentifier: "com.example.rail")
    mark("open", ["case": name])
    app.launch()
    XCUIDevice.shared.orientation = wide
    defer { app.terminate() }
    @MainActor func ready(_ step: String, _ w: Int, _ h: Int) {
      let size = CGSize(width: w, height: h)
      let settled = app.wait(for: \.frame.size, toEqual: size, timeout: 10)
      mark("size", ["settled": settled, "frame": NSCoder.string(for: app.frame)])
      sample(app, step)
      XCTAssertEqual(app.frame.size, size)
    }
    ready(name + "-opened", 951, 669)
    drag(app, path, speed)
    sample(app, name + "-lifted")
    if checkRotation {
      XCUIDevice.shared.orientation = tall
      ready("portrait", 669, 951)
      drag(app, .up(350), speed)
      sample(app, "portrait-lifted")
      XCUIDevice.shared.orientation = wide
      ready("back", 951, 669)
    }
    drag(app, .up(690), speed)
    sample(app, name + "-control")
  }

  @MainActor func testReadAlongTheEdge() throws {
    continueAfterFailure = false
    let speed = try matchSpeed(on: gauge())
    visit("rows", .up(690), speed, checkRotation: true)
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
