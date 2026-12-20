import AppKit
import Carbon

@MainActor
private func stillInSwitcher(from front: NSRunningApplication, with dock: NSRunningApplication) throws {
  let active = NSWorkspace.shared.frontmostApplication
  try require(active == front || active == dock, "left the switcher")
}

private func windowsOf(_ pid: pid_t) throws -> Set<Int> {
  guard let rows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
  else { throw Failure(message: "cannot see the switcher") }
  return Set(rows.filter { $0[kCGWindowOwnerPID as String] as? Int32 == pid }
    .compactMap { $0[kCGWindowNumber as String] as? Int })
}

private struct ForShelf: Encodable {
  let role: String?
  let subrole: String?
  let selected: Bool?
  let parentRole: String?
  init(_ node: AXUIElement) {
    role = attribute(node, kAXRoleAttribute) as? String
    subrole = attribute(node, kAXSubroleAttribute) as? String
    selected = attribute(node, kAXSelectedAttribute) as? Bool
    parentRole = relatedElement(node, kAXParentAttribute).flatMap { attribute($0, kAXRoleAttribute) as? String }
  }
}

private struct Switch: Encodable {
  let tabs: Int
  let newDockSurfaces: Int
  let shelf: [ForShelf]
  let returnedTo: String
}

// Always enter from our own frontmost app. Keep Command down as a user
// would while finding Shelf, and release it even if an observation fails.
@MainActor
private func commandTab(_ tabs: Int, from front: NSRunningApplication,
  lookingFor shelf: NSRunningApplication) async throws -> String
{
  func key(_ code: Int, down: Bool, command: Bool) throws -> CGEvent {
    guard let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(code), keyDown: down)
    else { throw Failure(message: "cannot make a key event") }
    event.flags = command ? .maskCommand : []
    return event
  }
  let dock = try one(NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.dock"), "Dock")
  let pid = dock.processIdentifier
  let before = try windowsOf(pid)
  let down = try key(kVK_Command, down: true, command: true)
  let up = try key(kVK_Command, down: false, command: false)
  let next = try key(kVK_Tab, down: true, command: true)
  let lift = try key(kVK_Tab, down: false, command: true)
  try require(CGPreflightPostEventAccess() && NSWorkspace.shared.frontmostApplication == front, "wrong front app")

  let surfaces: Int
  let showingUs: [ForShelf]
  do {
    defer { post(up) }
    post(down)
    for _ in 0..<tabs {
      try await Task.sleep(for: .milliseconds(300))
      try stillInSwitcher(from: front, with: dock)
      defer { post(lift) }
      post(next)
      try await Task.sleep(for: .milliseconds(90))
    }
    try await Task.sleep(for: .milliseconds(400))
    surfaces = try windowsOf(pid).subtracting(before).count
    showingUs = try accessibleElements(pid).filter { Control($0).names.contains("Shelf") }.map(ForShelf.init)
  }
  try await Task.sleep(for: .milliseconds(600))
  let result = NSWorkspace.shared.frontmostApplication
  let found = result == shelf ? "shelf" : result == front ? "hello" : "other"
  try emit(Switch(tabs: tabs, newDockSurfaces: surfaces, shelf: showingUs, returnedTo: found))
  try require(surfaces > 0, "did not see the switcher")
  return found
}

extension Windows {
  func findShelf(inSwitcherFrom hello: Visit) async throws {
    let other = try await hello.open(nil)
    do {
      try await hello.measure(.hello, other, "regular")
      let count = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }.count
      try require((2...10).contains(count), "unexpected switcher size")
      for tab in 1...(count + 1) {
        if !other.isActive {
          _ = try await hello.open(nil, in: other)
          try await hello.settled("resumeHello", other, "regular") { $0.windows.count == 1 && $0.active }
        }
        let found = try await commandTab(tab, from: other, lookingFor: app)
        if found == "shelf" || (found == "hello" && tab > 1) {
          let ours = found == "shelf"
          try require(ours == (policy == "regular"), "unexpected Shelf membership in the switcher")
          if ours {
            _ = try await hello.open(nil, in: other)
            try await hello.settled("warmHello", other, "regular") { $0.windows.count == 1 && $0.active }
            let warm = try await commandTab(1, from: other, lookingFor: app)
            try require(warm == "shelf", "missed the most recent regular app")
          }
          try await shelf.settled("commandTab", app, policy) { $0.windows.count == 1 && $0.active == ours }
          try await hello.quit(other)
          return
        }
      }
      throw Failure(message: "did not see the switcher wrap")
    } catch {
      if !other.isTerminated { try await hello.quit(other) }
      throw error
    }
  }
}
