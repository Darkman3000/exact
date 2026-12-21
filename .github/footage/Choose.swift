import AppKit
import ApplicationServices

func role(_ n: AXUIElement) -> String { attribute(n, kAXRoleAttribute) as? String ?? "" }

func named(_ n: AXUIElement, _ name: String) -> Bool {
  [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, "AXFilename"]
    .contains { attribute(n, $0) as? String == name }
}

func nodes(_ root: AXUIElement, withinPage: Bool = true) throws -> [AXUIElement] {
  var found: [AXUIElement] = [], queue = [root]
  while let n = queue.popLast() {
    if found.contains(where: { CFEqual($0, n) }) { continue }
    found.append(n)
    try require(found.count < 4000, "AX tree grew too large")
    if role(n) == kAXMenuRole || !withinPage && role(n) == "AXWebArea" { continue }
    if let children = attribute(n, kAXChildrenAttribute) as? [AXUIElement] {
      queue.append(contentsOf: children)
    }
  }
  return found
}

func enabled(_ n: AXUIElement) -> Bool { attribute(n, kAXEnabledAttribute) as? Bool ?? false }

func url(_ n: AXUIElement, _ key: String) -> URL? {
  if let u = attribute(n, key) as? URL { return u }
  return (attribute(n, key) as? String).flatMap { URL(string: $0) }
}

struct Page {
  let window: AXUIElement, area: AXUIElement
}

@MainActor
struct Safari {
  let app: NSRunningApplication
  let site: URL
  let movie: URL
  var exact: Bool { site.port == 18744 }
  var ax: AXUIElement { AXUIElementCreateApplication(app.processIdentifier) }
  func mark(_ result: String) throws {
    try emit(["step": result, "site": site.absoluteString, "pid": String(app.processIdentifier),
      "uptime": String(ProcessInfo.processInfo.systemUptime)])
  }

  func ours(_ area: AXUIElement, in window: AXUIElement) -> Bool {
    role(area) == "AXWebArea" &&
      (url(area, kAXURLAttribute) ?? url(window, kAXDocumentAttribute)) == site
  }

  func page() throws -> Page? {
    var pages: [Page] = []
    for w in attribute(ax, kAXWindowsAttribute) as? [AXUIElement] ?? [] {
      for area in try nodes(w, withinPage: false) where ours(area, in: w) {
        pages.append(Page(window: w, area: area))
      }
    }
    return pages.count == 1 ? pages.first : nil
  }

  func read(_ page: Page) throws -> [AXUIElement] {
    try require(ours(page.area, in: page.window), "left the test page")
    return try nodes(page.area)
  }

  func panels(_ page: Page) throws -> [AXUIElement] {
    try nodes(page.window, withinPage: false).filter {
      role($0) == kAXSheetRole || attribute($0, kAXModalAttribute) as? Bool == true
    }
  }

  func button(_ page: Page, cancel: Bool) throws -> AXUIElement? {
    for panel in try panels(page).reversed() {
      let names = cancel ? ["Cancel"] : ["Choose", "Open", "Upload"]
      if let b = relatedElement(panel, cancel ? kAXCancelButtonAttribute : kAXDefaultButtonAttribute),
        names.contains(where: { named(b, $0) }) { return b }
      if let b = try nodes(panel).first(where: { b in
        role(b) == kAXButtonRole && names.contains(where: { named(b, $0) })
      }) { return b }
    }
    return nil
  }

  func front() throws {
    try require(!app.isTerminated, "Safari exited")
    let current = NSWorkspace.shared.frontmostApplication
    try require(current?.processIdentifier == app.processIdentifier, "Safari has no focus")
  }

  func wait<T>(_ step: String, _ test: () throws -> T?) async throws -> T {
    let end = ProcessInfo.processInfo.systemUptime + 30
    while ProcessInfo.processInfo.systemUptime < end {
      if let v = try test() { try mark(step); return v }
      try await Task.sleep(for: .milliseconds(200))
    }
    // Keep roles and known control names to tell a first-run window
    // from a file dialog without recording any other tab or file names.
    let names = ["Cancel", "Open", "Choose", "Upload", "Continue", "Not Now", "Start Using Safari",
                 "Choose clip…", "Send part", "Send a clip", "Open a video", movie.lastPathComponent]
    var counts: [String: Int] = [:]
    for w in attribute(ax, kAXWindowsAttribute) as? [AXUIElement] ?? [] {
      var allowed = try nodes(w, withinPage: false)
      for area in allowed.filter({ ours($0, in: w) }) { allowed += try nodes(area) }
      for n in allowed {
        let name = names.first(where: { named(n, $0) }) ?? ""
        counts[role(n) + " " + name, default: 0] += 1
      }
    }
    try emit(counts)
    if let focus = relatedElement(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute) {
      try emit(["focus": role(focus)])
    }
    throw Failure(message: "Did not see " + step)
  }

  func see(_ page: Page, _ name: String) async throws {
    let _: AXUIElement = try await wait(name) { try read(page).first { named($0, name) } }
  }

  func tap(_ page: Page, _ name: String) async throws {
    let b: AXUIElement = try await wait(name + " button") {
      try read(page).first { role($0) == kAXButtonRole && named($0, name) && enabled($0) }
    }
    _ = AXUIElementPerformAction(b, "AXScrollToVisible" as CFString)
    try await Task.sleep(for: .milliseconds(300))
    try front()
    try await click(b, name)
  }

  func showPicker(_ page: Page) async throws -> AXUIElement {
    try await tap(page, "Choose clip…")
    return try await wait("Open dialog with Cancel and file choice buttons") {
      guard try button(page, cancel: false) != nil else { return nil }
      return try button(page, cancel: true)
    }
  }

  func key(_ code: CGKeyCode, _ flags: CGEventFlags = []) async throws {
    try front()
    let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true)!
    let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)!
    down.flags = flags
    up.flags = flags
    defer { post(up) }
    post(down)
    try await Task.sleep(for: .milliseconds(80))
  }

  func field(_ page: Page) throws -> AXUIElement? {
    guard let focus = relatedElement(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute),
      [kAXTextFieldRole, kAXComboBoxRole].contains(role(focus))
    else { return nil }
    // The Go to Folder field belongs to the sheet, never the page or address bar.
    for panel in try panels(page) {
      if try nodes(panel).contains(where: { CFEqual($0, focus) }) { return focus }
    }
    return nil
  }

  func choose(_ page: Page) async throws {
    _ = try await showPicker(page)
    try await key(5, [.maskCommand, .maskShift]) // Go to Folder
    let _: AXUIElement = try await wait("File path field") { try field(page) }
    NSPasteboard.general.clearContents()
    try require(NSPasteboard.general.setString(movie.path, forType: .string), "could not copy the clip path")
    try require(field(page) != nil, "lost the path field")
    try await key(9, .maskCommand)
    let _: AXUIElement = try await wait("Path to " + movie.lastPathComponent) {
      if let input = try field(page), named(input, movie.path) { return input }
      return nil
    }
    try await key(36)
    enum Next { case pick(AXUIElement), ready }
    let next: Next = try await wait("Selected " + movie.lastPathComponent) {
      let sheets = try panels(page)
      if sheets.isEmpty {
        return try read(page).contains { named($0, movie.lastPathComponent) } ? .ready : nil
      }
      if try field(page) != nil { return nil }
      guard let b = try button(page, cancel: false), enabled(b) else { return nil }
      for panel in sheets {
        if try nodes(panel).contains(where: { named($0, movie.lastPathComponent) || url($0, kAXURLAttribute) == movie || named($0, FileManager.default.displayName(atPath: movie.path)) }) {
          return .pick(b)
        }
      }
      return nil
    }
    if case .pick(let b) = next { try await click(b, "Open selection") }
    let _: Bool = try await wait("Returned from file choice") { try panels(page).isEmpty ? true : nil }
    try await see(page, movie.lastPathComponent)
    try await see(page, exact ? "75,101,357 bytes · 15 parts" : "75,101,357 bytes")
  }

  func run() async throws {
    let page: Page = try await wait("Safari tab for " + site.absoluteString) { try self.page() }
    try await see(page, exact ? "Send a clip" : "Open a video")
    let initial = exact
      ? "To pick up after a break, keep a copy of your clip here."
      : "Choose a clip to get started."
    try await see(page, initial)
    let cancel = try await showPicker(page)
    try await click(cancel, "Cancel")
    let _: Bool = try await wait("Dialog closed") { try panels(page).isEmpty ? true : nil }
    try await see(page, initial)
    try await choose(page)
    if exact {
      try await tap(page, "Send part")
      try await see(page, "Part 2 of 15 arrived")
      try await see(page, "5,242,880 of 5,242,880 bytes sent")
    } else {
      try await see(page, "A real click")
    }
    try mark("Done")
  }
}

@main
enum CheckSafari {
  @MainActor static func main() async {
    do {
      let site = URL(string: CommandLine.arguments[1])!
      let movie = URL(fileURLWithPath: CommandLine.arguments[2])
      try require(site.host == "127.0.0.1" && [18744,18745].contains(site.port ?? 0), "expected the test server")
      try require(AXIsProcessTrusted() && CGPreflightPostEventAccess(), "no UI access")
      let ws = NSWorkspace.shared, id = "com.apple.Safari"
      let location = ws.urlForApplication(withBundleIdentifier: id)!
      let info = Bundle(url: location)!.infoDictionary!
      try emit(["name": id, "version": info["CFBundleShortVersionString"] as! String, "build": info["CFBundleVersion"] as! String])
      let config = NSWorkspace.OpenConfiguration()
      config.activates = true
      let app = try await ws.open([site], withApplicationAt: location, configuration: config)
      try require(app.bundleIdentifier == id, "expected Safari")
      try await Safari(app: app, site: site, movie: movie).run()
    } catch {
      try? emit(["error": String(describing:error)])
      exit(1)
    }
  }
}
