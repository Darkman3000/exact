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

  @MainActor func testRunner() {
    XCUIDevice.shared.press(.home)
    XCTAssertFalse(XCUIScreen.main.screenshot().pngRepresentation.isEmpty)
  }

  @MainActor func testPage0() throws { try visit("page-0") }
  @MainActor func testPage100() throws { try visit("page-100") }
  @MainActor func testPage300() throws { try visit("page-300") }
  @MainActor func testPage600() throws { try visit("page-600") }
  @MainActor func testSheet0() throws { try visit("sheet-0") }
  @MainActor func testSheet100() throws { try visit("sheet-100") }
  @MainActor func testSheet300() throws { try visit("sheet-300") }

  @MainActor func testZPageEnd() throws { try visit("page-600", scroll: true) }
  @MainActor func testZSheetEnd() throws { try visit("sheet-300", scroll: true) }

  @MainActor private func visit(_ route: String, scroll: Bool = false) throws {
    continueAfterFailure = false
    let env = ProcessInfo.processInfo.environment
    let labels = try XCTUnwrap(env["PRESS_LINKS"]).components(separatedBy: " ")
    let mode = try XCTUnwrap(env["PRESS_MODE"])
    XCTAssertEqual(scroll, mode == "geometry")
    let request = UUID().uuidString
    let name = scroll ? route + "-end" : route
    let app = XCUIApplication(bundleIdentifier: "org.example.presscost")

    func mark(_ step: String, _ facts: [String: Any] = [:]) {
      events.append([
        "step": step, "at": Date().timeIntervalSince1970,
        "uptime": ProcessInfo.processInfo.systemUptime, "facts": facts,
      ])
    }
    func find(_ label: String) -> XCUIElement {
      app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
        .firstMatch
    }
    func capture(_ name: String) {
      mark(name + "-start")
      keep(name, XCTAttachment(screenshot: XCUIScreen.main.screenshot()))
      mark(name + "-end")
    }

    func sample(_ step: String) {
      let name = "org.example.press.\(request).\(step)"
      let saved = XCTDarwinNotificationExpectation(notificationName: name + ".done")
      mark(step + "-request", ["token": request])
      CFNotificationCenterPostNotification(
        CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(rawValue: name as CFString),
        nil, nil, true)
      wait(for: [saved], timeout: 10)
      mark(step + "-saved")
    }

    XCUIDevice.shared.orientation = .portrait
    let sheet = route.hasPrefix("sheet-")
    let n = try XCTUnwrap(Int(route.components(separatedBy: "-").last ?? ""))
    app.terminate()
    XCTAssertTrue(app.wait(for: .notRunning, timeout: 10))
    let tag = try XCTUnwrap(labels.firstIndex(of: route))
    app.launchEnvironment = [
      "DYLD_INSERT_LIBRARIES": try XCTUnwrap(env["PRESS_RECORDER"]),
      "PRESS_MODE": mode, "PRESS_TAG": String(tag),
    ]
    if scroll { app.launchEnvironment["PRESS_PROBE"] = request }
    mark("launch", ["route": name, "mode": mode, "tag": tag])
    app.launch()
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))

    let title = "\(n) rows"
    let home = find((sheet ? "Open a sheet of " : "Push a page of ") + title)
    let heading = find(title)
    for press in 1...(scroll || mode == "calibration" ? 1 : 3) {
      let visit = "\(name)-\(press)"
      XCTAssertTrue(home.wait(for: \.isHittable, toEqual: true, timeout: 30), app.debugDescription)
      XCTAssertFalse(heading.exists)
      mark("ready", ["visit": visit, "link": rect(home), "window": rect(app)])
      if press == 1 { capture(visit + "-home") }
      let point = home.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      let p = point.screenPoint
      mark("aim", ["x": p.x, "y": p.y])
      Thread.sleep(forTimeInterval: 2.5)
      mark("tap")
      point.tap()
      mark("returned")
      Thread.sleep(forTimeInterval: 1.8)

      mark("read")
      XCTAssertTrue(heading.waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertTrue(app.frame.contains(heading.frame))
      if n > 0 {
        let first = find("Row 1")
        XCTAssertTrue(first.exists && app.frame.contains(first.frame), app.debugDescription)
      }
      mark("opened", ["label": heading.label, "title": rect(heading)])
      capture(visit + "-destination")

      if scroll {
        let first = find("Row 1")
        let next = find("Row 2")
        let last = find("Row \(n)")
        XCTAssertTrue(first.isHittable && next.isHittable)
        XCTAssertFalse(last.isHittable)
        mark("top", ["first": rect(first), "next": rect(next)])
        sample("jump")
        mark("at-limit", ["present": last.waitForExistence(timeout: 5)])
        capture(visit + "-at-limit")
        sample("land")
        for _ in 0..<3 { app.swipeUp(velocity: .fast) }

        let hit = last.wait(for: \.isHittable, toEqual: true, timeout: 5)
        let reached = hit && app.frame.contains(last.frame)
        mark("bottom", [
          "swipes": 3, "present": last.exists, "reached": reached,
          "last": last.exists ? rect(last) : [],
        ])
        capture(visit + "-after-swipes")
        sample("swiped")
        XCTAssertFalse(first.isHittable)

        // Test for a missed size update after recording the result at rest.
        sample("layout")
        capture(visit + "-relayout")
        sample("next-jump")
        let hitAfterLayout = last.wait(for: \.isHittable, toEqual: true, timeout: 5)
        mark("after-layout", [
          "present": last.exists, "reached": hitAfterLayout && app.frame.contains(last.frame),
          "last": last.exists ? rect(last) : [],
        ])
        capture(visit + "-after-layout")
        sample("end")
        XCTAssertTrue(reached, "The last row must be visible at rest before the extra layout.")
      }

      if sheet {
        let close = find("Close")
        XCTAssertTrue(close.isHittable)
        mark("dismiss", ["button": rect(close)])
        close.tap()
      } else {
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.isHittable)
        mark("back", ["button": rect(back), "label": back.label])
        back.tap()
      }
      XCTAssertTrue(heading.waitForNonExistence(timeout: 10))
      XCTAssertTrue(home.wait(for: \.isHittable, toEqual: true, timeout: 10))
      mark("home", ["label": home.label])
    }
    Thread.sleep(forTimeInterval: 2.5)
    capture(name + "-returned")
    app.terminate()
    XCTAssertTrue(app.wait(for: .notRunning, timeout: 10))
    mark("end", ["route": name])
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
