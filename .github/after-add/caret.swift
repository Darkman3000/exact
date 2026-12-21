import XCTest
import UIKit

@MainActor final class Observe: XCTestCase {
  var app: XCUIApplication!
  var frame = 0
  var screen = ""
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
    var row = detail
    row["step"] = step
    row["uptime"] = uptime
    if screen == "note" {
      let field = note
      row["keyboard"] = board.exists
      row["kind"] = label("kind")
      row["draft"] = label("draft")
      if field.exists {
        row["field"] = String(describing: field.elementType)
        row["edit"] = field.value as? String
        row["bounds"] = String(describing: field.frame)
      }
    } else {
      row["controls"] = try visibleControls()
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


  func hitField(_ site: String, step: String) throws {
    let field = note
    try check(until { field.exists && field.isHittable }, "Can’t reach Note")
    if site == "activation" {
      try record(step, ["site": "XCTest's own point"], seen: true)
      note.tap()
      return
    }
    let f = field.frame
    let target: CGPoint
    switch site {
    case "center": target = CGPoint(x: f.midX, y: f.midY)
    case "line": target = CGPoint(x: f.minX + 16, y: f.minY + 16)
    case "bottom": target = CGPoint(x: f.midX, y: f.maxY - 12)
    default: throw Missing(reason: "No point named " + site)
    }
    let origin = app.frame.origin
    let at = app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: target.x - origin.x, dy: target.y - origin.y))
    let p = at.screenPoint
    try check(f.contains(p) && app.frame.contains(p), "Tap must land inside the note")
    try record(step, ["site": site, "x": p.x, "y": p.y], seen: true)
    at.tap()
  }

  func writeANote(_ t: Ticket) throws {
    try check(add.waitForExistence(timeout: 30) && label("kind") == "No attachment" &&
      !board.exists && label("draft").map(normal) == "draft ·",
      "The composer should be empty")
    try record("New note", ["bundle": t.bundle, "story": t.story], seen: true)
    switch t.story {
    case "dismiss": try menu(nil)
    case "add": try menu("Photo")
    case "new", "caret": break
    default: throw Missing(reason: "No story named " + t.story)
    }
    try hitField(t.point, step: "Tap the note")
    let keyboard = board.waitForExistence(timeout: 4)
    try record("After the tap", ["canType": keyboard], seen: true)
    if !keyboard {
      try hitField("line", step: "Try the first line")
      try record("After retry", ["canType": board.waitForExistence(timeout: 4)], seen: true)
      if !board.exists { return }
    }
    try key("m")
    try read("m", step: "Typed a letter")
    if t.story == "caret" {
      for letter in ["return", "b", "r", "e", "a", "d"] { try key(letter) }
      try read("m\nbread", step: "Both lines")
      let right = note.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0))
        .withOffset(CGVector(dx: 0, dy: 16))
      try record("Tap the first line", ["at": String(describing: right.screenPoint)])
      right.tap()
      try key("i")
      try read("mi\nbread", step: "Insertion point")
      try menu(t.choice)
      try key("l")
      try read("mil\nbread", step: "Next letter")
      try key("k")
      try read("milk\nbread", step: "Finished the list")
    }
  }

  func visibleControls() throws -> [[String: Any]] {
    let scene = try app.snapshot()
    var rows: [[String: Any]] = []
    func read(_ view: XCUIElementSnapshot, _ clip: CGRect) {
      let r = view.frame
      let visible = clip.intersection(r)
      if !visible.isEmpty && (!view.label.isEmpty || !view.identifier.isEmpty) {
        var row: [String: Any] = [
          "id": view.identifier, "type": String(describing: view.elementType),
          "label": view.label, "enabled": view.isEnabled,
          "frame": String(describing: r), "visible": String(describing: visible),
        ]
        row["value"] = view.value as? String
        rows.append(row)
      }
      let clips = view.elementType == .scrollView || view.elementType == .window
      for child in view.children { read(child, clips ? visible : clip) }
    }
    read(scene, scene.frame)
    return rows
  }

  func control(_ name: String) -> XCUIElement {
    app.descendants(matching: .any).matching(identifier: name).firstMatch
  }

  func reach(_ name: String) throws -> XCUIElement {
    let item = control(name)
    let height = app.frame.height
    for _ in 0..<8 {
      let bounds = item.exists ? item.frame : .null
      let safe = app.frame.inset(by: UIEdgeInsets(top: 62, left: 0, bottom: 30, right: 0))
      if !bounds.isEmpty && !bounds.isNull && safe.contains(
        CGPoint(x: bounds.midX, y: bounds.midY)
      ) && item.isHittable { return item }

      let above = !bounds.isNull && bounds.midY < safe.midY
      let top = app.coordinate(withNormalizedOffset: .zero)
      // Scroll in the gutter, clear of the switches.
      let upper = top.withOffset(CGVector(dx: 10, dy: height * 0.4))
      let lower = top.withOffset(CGVector(dx: 10, dy: height * 0.75))
      try record(above ? "Scroll back" : "Scroll down", ["to": name], seen: true)
      let start = above ? upper : lower
      start.press(forDuration: 0.1, thenDragTo: above ? lower : upper)
    }
    throw Missing(reason: "Can’t reach " + name)
  }

  func pressControl(_ id: String, drag: Bool = false, hold: Bool = false) throws {
    let field = try reach(id)
    let at = field.coordinate(withNormalizedOffset: CGVector(dx: drag ? 0.3 : 0.5, dy: 0.5))
    let p = at.screenPoint
    try record(drag ? "Drag" : hold ? "Hold" : "Tap", ["x": p.x, "y": p.y, "id": id], seen: true)
    if drag {
      at.press(forDuration: 0.2, thenDragTo: at.withOffset(CGVector(dx: 0.65 * field.frame.width, dy: 0)))
    } else if hold {
      at.press(forDuration: 0.25)
    } else {
      at.tap()
    }
    try record("After " + id, seen: true)
  }

  func useShelf(_ t: Ticket) throws {
    try check(control("delivery").waitForExistence(timeout: 30) &&
      label("delivery") == "Send by mail", "Start with Pick up off")
    try record("New delivery", ["task": t.story], seen: true)
    if t.story == "pickup" {
      if t.choice == "settled" {
        Thread.sleep(forTimeInterval: 1)
        try record("Before the first tap", seen: true)
      }
      for _ in 0..<4 { try pressControl("pickup") }
      for _ in 0..<2 { try pressControl("pickup", hold: true) }
      try record("After the last hold", seen: true)
    } else if t.story == "remind" {
      try pressControl("remind", drag: t.point == "drag")
      try pressControl("remind")
      try pressControl("reserved")
      try pressControl("reserve")
    } else if t.story == "choose" {
      try pressControl("shelf")
      try check(until { choice("Beta") != nil }, "The menu should offer Beta")
      try record("Choose Beta", seen: true)
      try XCTUnwrap(choice("Beta")).tap()
      try record("Selection", ["changed": until { label("label") == "Beta" }], seen: true)
      try pressControl("update")
    } else { throw Missing(reason: t.story) }
  }

  struct Ticket: Decodable {
    let run: String
    let index: Int
    let visit: String
    let bundle: String
    let screen: String
    let story: String
    let point: String
    let choice: String?
  }

  func validName(_ s: String) -> Bool {
    !s.isEmpty && s.count < 120 && s.allSatisfy { "abcdefghijklmnopqrstuvwxyz0123456789-".contains($0) }
  }

  func testScript() throws {
    continueAfterFailure = false
    let fm = FileManager.default
    let run = try XCTUnwrap(ProcessInfo.processInfo.environment["CHECK_RUN"])
    guard validName(run) else { throw Missing(reason: "Bad run name") }
    let inbox = fm.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent(run, isDirectory: true)
    try fm.createDirectory(at: inbox, withIntermediateDirectories: false)
    let pid = ProcessInfo.processInfo.processIdentifier
    func say(_ file: String, _ row: [String: Any]) throws {
      try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
        .write(to: inbox.appendingPathComponent(file), options: [.atomic])
    }
    try say("ready.json", [
      "run": run, "app": Bundle.main.bundleIdentifier ?? "", "pid": pid,
      "test": Bundle(for: Self.self).executablePath ?? "",
    ])

    // The host gives us one ticket at a time so it can check the signed app
    // that's actually on the screen and start a recording before our taps.
    for i in 1...200 {
      let input = inbox.appendingPathComponent("ask-\(i).json")
      let limit = ProcessInfo.processInfo.systemUptime + 360
      while !fm.fileExists(atPath: input.path) {
        if ProcessInfo.processInfo.systemUptime > limit { throw Missing(reason: "No visit to run") }
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.2))
      }
      let t = try JSONDecoder().decode(Ticket.self, from: Data(contentsOf: input))
      guard t.run == run && i == t.index && validName(t.visit) else {
        throw Missing(reason: "Wrong ticket")
      }
      var row: [String: Any] = ["run": run, "index": i, "visit": t.visit, "pid": pid]
      if t.screen == "stop" {
        try say("seen-\(i).json", row)
        return
      }
      guard t.bundle.hasPrefix("org.example.") else { throw Missing(reason: "Unknown app") }
      folder = inbox.appendingPathComponent(t.visit, isDirectory: true)
      try fm.createDirectory(at: folder, withIntermediateDirectories: false)
      frame = 0
      screen = t.screen
      do {
        app = XCUIApplication(bundleIdentifier: t.bundle)
        try check(app.wait(for: .runningForeground, timeout: 30), "App should be in front")
        switch t.screen {
        case "delivery": try useShelf(t)
        case "note": try writeANote(t)
        default: throw Missing(reason: "No screen named " + t.screen)
        }
        try record("Done")
      } catch {
        row["failed"] = String(describing: error)
        try record("Check the screen", ["failure": row["failed"]!], seen: true)
      }
      row["frames"] = frame
      try say("seen-\(i).json", row)
    }
    throw Missing(reason: "Too many visits")
  }

}
