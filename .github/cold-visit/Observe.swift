import UIKit
import XCTest

final class Observe: XCTestCase {
  private var events = [[String: Any]]()

  // XCTest can end a failed visit without running a Swift defer.
  override func tearDownWithError() throws {
    let data = try JSONSerialization.data(
      withJSONObject: events, options: [.prettyPrinted, .sortedKeys])
    keep("events", XCTAttachment(data: data, uniformTypeIdentifier: "public.json"))
    try super.tearDownWithError()
  }

  @MainActor func testHomeRight() {
    continueAfterFailure = false
    let device = XCUIDevice.shared
    let id = "org.example.glassvisit"
    let cold = XCUIApplication(bundleIdentifier: id)
    let turn = XCUIApplication(bundleIdentifier: "org.example.measureturn")

    func mark(_ name: String, _ facts: [String: Any] = [:]) {
      events.append([
        "name": name, "at": Date().timeIntervalSince1970,
        "uptime": ProcessInfo.processInfo.systemUptime,
        "facts": facts,
      ])
    }
    func capture(_ name: String) {
      mark(name + "-start")
      keep(name, XCTAttachment(screenshot: XCUIScreen.main.screenshot()))
      mark(name + "-end")
    }

    cold.terminate()
    XCTAssertTrue(cold.wait(for: .notRunning, timeout: 10))
    turn.launch()
    device.orientation = .landscapeRight
    let gauge = "Right-874-402"
    XCTAssertTrue(turn.staticTexts[gauge].waitForExistence(timeout: 8), turn.debugDescription)
    mark("pose", ["gauge": gauge, "frame": rect(turn), "throughHome": true])
    capture("pose")
    device.press(.home)
    let icon = XCUIApplication(bundleIdentifier: "com.apple.springboard").icons["FirstSave"]
    XCTAssertTrue(icon.waitForExistence(timeout: 8))
    capture("home")
    XCTAssertEqual(cold.state, .notRunning)
    XCTAssertEqual(device.orientation, .landscapeRight)
    mark("launch", ["state": cold.state.rawValue, "pose": device.orientation.rawValue])
    icon.tap()
    capture("opened")
    // Let the screen settle on film before we ask FirstSave about its controls.
    Thread.sleep(forTimeInterval: 1.5)
    capture("untouched")

    let app = XCUIApplication(bundleIdentifier: id)
    @MainActor func checkZero(_ step: String, _ seconds: TimeInterval) -> Bool {
      mark(step, ["pose": device.orientation.rawValue])
      let seen = app.staticTexts["Saved 0"].waitForExistence(timeout: seconds)
      mark(step + "-end", ["found": seen])
      return seen
    }
    if !checkZero("read", 10) {
      capture("missed")
      if !checkZero("held", 30) {
        capture("before-turn")
        keep("tree-at-close", XCTAttachment(string: app.debugDescription))
        mark("turn", ["state": app.state.rawValue, "pose": device.orientation.rawValue])
        device.orientation = .portrait
        _ = checkZero("turned", 10)
      }
      capture("too-late")
      XCTFail("FirstSave missed the first ten-second check.")
      return
    }
    let compare = app.buttons["Compare"]
    XCTAssertTrue(compare.isHittable)
    let inFront = app.wait(for: .runningForeground, timeout: 10)
    mark("visible", ["inFront": inFront, "cold": cold.state.rawValue, "fresh": app.state.rawValue])
    mark("zero", ["frame": rect(app)])
    keep("tree-at-zero", XCTAttachment(string: app.debugDescription))
    capture("zero")
    XCTAssertFalse(app.buttons["fresh-account"].exists)
    mark("compare", ["frame": rect(compare)])
    compare.tap()
    XCTAssertTrue(app.buttons["fresh-account"].waitForExistence(timeout: 8))
    capture("compared")
    keep("tree-compared", XCTAttachment(string: app.debugDescription))
    for (i, name) in ["first-account", "fresh-account", "first-save", "fresh-save"].enumerated() {
      let button = app.buttons[name]
      mark("check", ["id": name])
      let ready = button.wait(for: \.isHittable, toEqual: true, timeout: 5)
      mark("checked", ["id": name, "ready": ready])
      XCTAssertTrue(ready, app.debugDescription)
      mark("tap", ["id": name, "title": button.label, "frame": rect(button)])
      button.tap()
      #if MENU
        let label = NSPredicate(format: "label == %@", "Save this copy")
        let item = app.descendants(matching: .any).matching(label).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 8), app.debugDescription)
        capture("menu-" + name)
        XCTAssertTrue(item.isHittable)
        mark("choose", ["title": item.label, "frame": rect(item)])
        item.tap()
      #endif
      let receipt = "Saved \(i + 1)"
      XCTAssertTrue(app.staticTexts[receipt].waitForExistence(timeout: 5))
      mark(receipt)
    }
    capture("four")
    XCTAssertEqual(app.frame.size, CGSize(width: 402, height: 874))
    XCTAssertEqual(app.buttons["fresh-account"].frame.size, CGSize(width: 318, height: 58))
    app.terminate()
    XCTAssertTrue(app.wait(for: .notRunning, timeout: 8))
    mark("quit")
    XCTAssertTrue(inFront, "XCTest could not confirm foreground state at Saved 0")
  }

  private func keep(_ name: String, _ file: XCTAttachment) {
    file.name = name
    file.lifetime = .keepAlways
    add(file)
  }

  @MainActor private func rect(_ element: XCUIElement) -> [Double] {
    let f = element.frame
    return [f.minX, f.minY, f.width, f.height]
  }
}
