import XCTest

@MainActor final class Observe: XCTestCase {
  var app: XCUIApplication!
  var frame = 0
  var folder: URL!
  var note: XCUIElement {
    let fields = app.textViews
    for field in fields.allElementsBoundByIndex where field.identifier == "note" || field.label == "Note" {
      return field
    }
    return app.descendants(matching: .any).matching(identifier: "note").firstMatch
  }
  var add: XCUIElement { app.buttons.matching(identifier: "add").firstMatch }
  var board: XCUIElement { app.keyboards.firstMatch }

  func until(_ condition: () -> Bool) -> Bool {
    let end = ProcessInfo.processInfo.systemUptime + 8
    repeat {
      if condition() { return true }
      RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
    } while ProcessInfo.processInfo.systemUptime < end
    return false
  }

  func label(_ id: String) -> String? {
    let el = app.descendants(matching: .any).matching(identifier: id).firstMatch
    return el.exists ? el.label : nil
  }

  func record(_ step: String, _ detail: [String: Any] = [:], seen: Bool = false) throws {
    let uptime = ProcessInfo.processInfo.systemUptime
    let field = note
    var row = detail
    row["step"] = step
    row["uptime"] = uptime
    row["keyboard"] = board.exists
    row["kind"] = label("kind")
    row["draft"] = label("draft")
    if field.exists {
      row["field"] = String(describing: field.elementType)
      row["edit"] = field.value as? String
      row["bounds"] = String(describing: field.frame)
    }
    frame += 1
    let path = folder.appendingPathComponent(String(format: "%03d", frame))
    let data = try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
    try data.write(to: path.appendingPathExtension("json"))
    print("ON SCREEN " + String(decoding: data, as: UTF8.self))
    if seen {
      try XCUIScreen.main.screenshot().pngRepresentation.write(to: path.appendingPathExtension("png"))
      try app.debugDescription.write(to: path.appendingPathExtension("txt"), atomically: true, encoding: .utf8)
    }
  }

  struct Missing: Error { let reason: String }
  func check(_ ok: Bool, _ reason: String) throws {
    if !ok {
      try record("Stopped", ["reason": reason], seen: true)
      throw Missing(reason: reason)
    }
  }

  // In particular, don't call typeText on the field after a choice. A stray
  // refocus there could hide a bug that leaves the user unable to keep writing.
  func key(_ label: String) throws {
    let p = NSPredicate(format: "label ==[c] %@", label)
    let key = board.descendants(matching: .any).matching(p).firstMatch
    try check(board.waitForExistence(timeout: 8) && until({ key.exists && key.isHittable }),
              "Can’t tap the \(label) key")
    try record("Key", ["label": key.label, "at": String(describing: key.frame)])
    key.tap()
  }

  func normal(_ s: String) -> String {
    s.lowercased().split(whereSeparator: { $0.isWhitespace }).joined(separator: " ")
  }
  func read(_ text: String, step: String) throws {
    let got = until {
      let edit = note.value as? String
      return edit?.lowercased() == text && label("draft").map(normal) == normal("Draft · " + text)
    }
    try check(got, "Expected \(text.debugDescription) in both the field and the draft")
    try record(step, seen: true)
  }

  func choice(_ caption: String) -> XCUIElement? {
    let p = NSPredicate(format: "label == %@", caption)
    return [app.buttons, app.menuItems].lazy.flatMap {
      $0.matching(p).allElementsBoundByIndex
    }.first(where: { $0.isHittable })
  }

  func menu(_ item: String?) throws {
    let avoid = [note.frame, add.frame] + (board.exists ? [board.frame] : [])
    let previous = try XCTUnwrap(label("kind"))
    try record("Tap Add")
    add.tap()
    let names = ["Photo", "Dictation"]
    try check(until { names.allSatisfy { choice($0) != nil } }, "Both items should be on screen")
    let items = try names.map { try XCTUnwrap(choice($0)).frame }
    try record("Add menu", ["choices": items.map { String(describing: $0) }], seen: true)
    if let item {
      try record("Choose", ["item": item])
      try XCTUnwrap(choice(item)).tap()
    } else {
      let covered = avoid + [items.reduce(CGRect.null) { $0.union($1) }]
      let area = app.frame.insetBy(dx: 50, dy: 90)
      var corner: CGPoint?
      for x in [area.maxX, area.minX] {
        for y in stride(from: area.midY, through: area.minY, by: -20) {
          let point = CGPoint(x: x, y: y)
          if !covered.contains(where: { $0.insetBy(dx: -36, dy: -24).contains(point) }) {
            corner = point
            break
          }
        }
        if corner != nil { break }
      }
      let point = try XCTUnwrap(corner)
      try record("Tap outside", ["x": point.x, "y": point.y])
      app.coordinate(withNormalizedOffset: .zero).withOffset(
        CGVector(dx: point.x - app.frame.minX, dy: point.y - app.frame.minY)
      ).tap()
    }
    try check(until {
      label("kind") == (item ?? previous) && names.allSatisfy { choice($0) == nil }
    }, "Menu should close and show \(item ?? previous)")
    try record("Menu closed", seen: true)
  }

  func testScript() throws {
    continueAfterFailure = false
    let env = ProcessInfo.processInfo.environment
    let id = try XCTUnwrap(env["ACCOUNT_APP"])
    let visit = try XCTUnwrap(env["VISIT"])
    let story = try XCTUnwrap(env["STORY"])
    folder = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent(visit, isDirectory: true)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    app = XCUIApplication(bundleIdentifier: id)
    app.activate()
    try check(app.wait(for: .runningForeground, timeout: 30) && add.waitForExistence(timeout: 30),
              "Add should be on the first screen")
    try check(label("kind") == "No attachment" && !board.exists, "Should start with a blank note")
    try record("New note", ["bundle": id, "story": story], seen: true)
    if story == "blank" {
      try menu(nil)
      try check(!board.exists, "Dismissing Add should leave the keyboard closed")
      try menu("Photo")
      try check(!board.exists, "Adding a photo should leave the keyboard closed")
    } else {
      if story == "dismiss" { try menu("Photo") }
      let point = note.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: 16, dy: 16))
      try check(app.state == .runningForeground && note.isHittable, "Can’t reach Note")
      try record("Tap the field", ["at": String(describing: point.screenPoint)])
      point.tap()
      for letter in ["m", "return", "b", "r", "e", "a", "d"] { try key(letter) }
      try read("m\nbread", step: "Both lines")
      let line = note.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0))
        .withOffset(CGVector(dx: 0, dy: 16))
      try record("Tap the first line", ["at": String(describing: line.screenPoint)])
      line.tap()
      try key("i")
      try read("mi\nbread", step: "Insertion point")
      try menu(story == "dismiss" ? nil : story)
      try key("l")
      try read("mil\nbread", step: "Next letter")
      try key("k")
      try read("milk\nbread", step: "Finished the list")
    }
    try record("Done")
  }
}
