import AppKit
import ApplicationServices

@MainActor
struct Windows {
  let shelf: Visit
  let app: NSRunningApplication
  let file: URL
  let policy: String
  let namedSizes: Bool
  var pid: pid_t { app.processIdentifier }

  func settings(_ node: Control) -> Bool { node.names.contains("File format") }
  func fileContents(_ node: Control) -> Bool { node.role == kAXTextAreaRole && node.expectedText }
  func showsSettings(_ view: ViewOfApp) -> Bool { view.controls.contains(where: settings) }
  func showsFile(_ view: ViewOfApp) -> Bool { view.controls.contains(where: fileContents) }

  func oneSettingsWindow(_ step: String) async throws -> Frame {
    let state = try await shelf.settled(step, app, policy, verify: showsSettings) { s in
      s.windows.count == 1
    }
    return try one(state.windows, step)
  }

  func keySurface() -> String {
    guard let tree = relatedElement(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute) else { return "none" }
    let tests: [(String, (Control) -> Bool)] = [
      ("settings", settings), ("file", fileContents), ("main", { $0.names.contains("Shelf width") }),
    ]
    for (name, contains) in tests {
      if let w = try? window(containing: contains, in: pid), CFEqual(tree, w) { return name }
    }
    return attribute(tree, kAXRoleAttribute) as? String ?? "unknown"
  }

  func choose(_ link: AXUIElement, named title: String) async throws {
    let before = app.isActive
    let key = keySurface()
    try await click(link)
    try await Task.sleep(for: .milliseconds(600))
    let after = keySurface()
    let visible = try !shelf.state(of: app, file: nil).windows.isEmpty
    try emit(["keyBeforeAndAfterClick": [key, after]])
    try emit(["activeBeforeAndAfterClick": [before, app.isActive]])
    let expected = title == "Settings" ? "settings" : "main"
    if (!visible || after != expected), try trayActions(named: title, in: pid).contains(where: { CFEqual($0, link) }) {
      try emit(["clickedTwice": title])
      try await click(link)
    }
  }

  struct Surface: Encodable {
    let subrole: String?
    let bounds: CGRect?
    let chosen: Bool
  }

  func recordFirstChoice(main: Bool, in folder: URL) async throws -> Frame {
    let step = main ? "openByFocus" : "firstSettings"
    let drawing = main ? "drawingMain" : "drawingSettings"
    func content(_ node: Control) -> Bool {
      main ? node.names.contains("Shelf width") : settings(node)
    }
    func verify(_ app: ViewOfApp) -> Bool { app.controls.contains(where: content) }

    let document = try await Camera.film(app, into: folder) {
      try await whileOpening(main ? "Open Shelf" : "Settings") {
        // A recording can add a system control over the traffic lights.
        // Keep every surface and identify the document by its content and frame.
        let shown = try await shelf.settled(drawing, app, policy, verify: verify) {
          !$0.windows.isEmpty && (!main || $0.active)
        }
        let page = try window(containing: content, in: pid)
        let surfaces = try accessibleElements(pid)
          .filter { Control($0).role == kAXWindowRole }
          .map { Surface(subrole: Control($0).subrole, bounds: try? bounds($0), chosen: CFEqual(page, $0)) }
        try emit(["surfaces": surfaces])
        let standard = try one(surfaces.filter { $0.subrole == kAXStandardWindowSubrole }, "standard window")
        guard standard.chosen, let rect = standard.bounds else { throw Failure(message: "no matching window") }
        return try one(shown.windows.filter { try $0.rect() == rect }, "visible frame")
      }
    }
    // Confirm the same document is now the only window before using its controls.
    try await shelf.settled(step, app, policy, verify: verify) {
      $0.windows == [document] && (!main || $0.active)
    }
    return document
  }

  func openSettings(_ step: String) async throws -> Frame {
    try await whileOpening("Settings") { try await oneSettingsWindow(step) }
  }

  func whileOpening(_ title: String, read: () async throws -> Frame) async throws -> Frame {
    let link = try await showTrayLink(title, in: pid)
    let pressTimes = Task {
      try await Task.sleep(for: .milliseconds(50))
      let begin = shelf.ms
      try await choose(link, named: title)
      let when = title == "Settings" ? "settingsPressMs" : "focusPressMs"
      try emit([when: [begin, shelf.ms]])
    }
    do {
      let frame = try await read()
      try await pressTimes.value
      return frame
    } catch {
      try await pressTimes.value
      throw error
    }
  }

  func resize(_ original: Frame, toMinimum minimum: CGSize) async throws -> Frame {
    let w = try window(containing: settings, in: pid)
    try await click(w, titleBar: true)
    try await shelf.settled("readyToResize", app, policy) { $0.windows.count == 1 && $0.active }
    try leaveRoomToResize(w)
    var frame = try await oneSettingsWindow("positioned")
    for (label, edge, delta) in [
      ("wider", Edge.right, CGFloat(80)), ("taller", .bottom, 20),
      ("minimumWidth", .right, -200), ("minimumHeight", .bottom, -200),
      ("myWidth", .right, 80), ("myHeight", .bottom, 60),
    ] {
      let before = try frame.rect().size
      try await drag(edge, by: delta, window: w, frame: frame)
      frame = try await oneSettingsWindow(label)
      var expected = before
      if edge == .right { expected.width = max(minimum.width, before.width + delta) }
      else { expected.height = max(minimum.height, before.height + delta) }
      let actual = try frame.rect().size
      try require(frame.number == original.number && actual == expected, "\(label) expected \(expected), got \(actual)")
    }
    return frame
  }

  func noWindows(_ step: String) async throws {
    _ = try await shelf.settled(step, app, "accessory") { $0.windows.isEmpty }
  }

  func tabBack(from hello: Visit) async throws {
    let w = try window(containing: { settings($0) || $0.names.contains("Shelf width") }, in: pid)
    try await click(w, titleBar: true)
    try await shelf.settled("clickedOurWindow", app, policy) { $0.windows.count == 1 && $0.active }
    try await findShelf(inSwitcherFrom: hello)
  }

  func fileAndSettings() async throws {
    let settingsWindow = try window(containing: settings, in: pid)
    _ = try await shelf.open(file, in: app)
    let two = try await shelf.settled(
      "fileAndSettings", app, policy, file, verify: { showsSettings($0) && showsFile($0) }
    ) { $0.windows.count == 2 && $0.windows.contains { $0.titleMatchesFile == true } }
    let number = try one(two.windows.filter { $0.titleMatchesFile == true }, "file").number
    let doc = try window(containing: fileContents, in: pid)
    let kept = try one(two.windows.filter { $0.number != number }, "Settings")
    try await click(doc, titleBar: true)
    try await shelf.settled("fileInFront", app, policy, file) {
      $0.windows.count == 2 && $0.windows.first?.number == number && $0.active && keySurface() == "file"
    }
    let link = try await showTrayLink("Settings", in: pid)
    try await choose(link, named: "Settings")
    try await shelf.settled("sameSettingsInFront", app, policy, file) {
      $0.windows.count == 2 && $0.windows.first == kept && $0.active && keySurface() == "settings"
    }
    func sameFile(_ state: State) -> Bool { state.windows.count == 1 && state.windows[0].number == number }
    try titleBarButton(kAXCloseButtonAttribute, of: settingsWindow, in: pid)
    try await shelf.settled("fileAfterSettingsClosed", app, policy, file, verify: showsFile, visible: sameFile)
    try titleBarButton(kAXMinimizeButtonAttribute, of: doc, in: pid)
    try await shelf.settled("fileMinimized", app, policy) {
      $0.windows.isEmpty && attribute(doc, kAXMinimizedAttribute) as? Bool == true
    }
    try ask(doc, toMinimize: false)
    try await shelf.settled("fileRestored", app, policy, file, verify: showsFile, visible: sameFile)
    try titleBarButton(kAXCloseButtonAttribute, of: doc, in: pid)
    try await noWindows("lastFileClosed")
    _ = try await shelf.open(file, in: app)
    try await shelf.settled("fileReopened", app, policy, file, verify: showsFile) {
      $0.windows.count == 1 && $0.windows[0].titleMatchesFile == true
    }
    try titleBarButton(kAXCloseButtonAttribute, of: window(containing: fileContents, in: pid), in: pid)
    try await noWindows("backToStatus")
  }

  func focusPrimary(_ step: String) async throws -> Frame {
    let open = try await showTrayLink("Open Shelf", in: pid)
    try await choose(open, named: "Open Shelf")
    let primary = try await shelf.settled(step, app, policy, verify: {
      $0.controls.contains { $0.names.contains("Shelf width") }
    }) { $0.windows.count == 1 && $0.active }
    return try one(primary.windows, "primary window")
  }

  func mainWindow(_ hello: Visit, initial: Frame) async throws {
    let primary = try window(containing: { $0.names.contains("Shelf width") }, in: pid)
    try titleBarButton(kAXMinimizeButtonAttribute, of: primary, in: pid)
    try await shelf.settled("primaryMinimized", app, policy) {
      $0.windows.isEmpty && attribute(primary, kAXMinimizedAttribute) as? Bool == true
    }
    let next = try await focusPrimary("focusMinimizedWindow")
    try require(next.number == initial.number, "focus made a different window")
    try await tabBack(from: hello)
    try titleBarButton(kAXCloseButtonAttribute, of: primary, in: pid)
    try await noWindows("primaryClosed")
  }

  func statusPopover(main: Bool) async throws {
    let choice = main ? "Open Shelf" : "Settings"
    try await noWindows(main ? "beforeFocus" : "beforeTray")
    _ = try await showTrayLink(choice, in: pid)
    try await shelf.settled("trayOnly", app, "accessory", verify: {
      $0.extras.contains { $0.names.contains(choice) }
    }) { $0.windows.isEmpty }
  }

  func sizes(_ hello: Visit, first: Frame) async throws {
    let rect = try first.rect()
    func fullSize(_ height: CGFloat) -> CGSize {
      NSWindow.frameRect(
        forContentRect: CGRect(x: 0, y: 0, width: 540, height: height),
        styleMask: [.titled, .closable, .resizable]
      ).size
    }
    try emit(["wantedFirstAndMinimum": [fullSize(560), fullSize(520)]])
    let mine: Frame
    if namedSizes {
      try require(rect.size == fullSize(560), "wrong Settings size at open")
      mine = try await resize(first, toMinimum: fullSize(520))
    } else {
      try require(rect.width > 540, "did not reproduce the wide window")
      mine = first
    }
    let reused = try await openSettings("reused")
    try require(reused == mine, "Settings lost its window or frame")

    try titleBarButton(kAXCloseButtonAttribute, of: window(containing: settings, in: pid), in: pid)
    try await noWindows("settingsClosed")
    let again = try await openSettings("settingsReopened")
    try require(again.rect() == mine.rect(), "Settings lost its saved frame")
    try await tabBack(from: hello)
  }
}
