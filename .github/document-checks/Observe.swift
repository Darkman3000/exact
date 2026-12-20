import ApplicationServices
import AppKit

func attribute(_ node: AXUIElement, _ key: String) -> CFTypeRef? {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(node, key as CFString, &value) == .success else { return nil }
  return value
}

func relatedElement(_ node: AXUIElement, _ key: String) -> AXUIElement? {
  guard let v = attribute(node, key), CFGetTypeID(v) == AXUIElementGetTypeID() else { return nil }
  return (v as! AXUIElement)
}

func accessibleElements(_ pid: pid_t, extrasOnly: Bool = false) throws -> [AXUIElement] {
  let app = AXUIElementCreateApplication(pid)
  var queue = [app]
  let extras = relatedElement(app, kAXExtrasMenuBarAttribute)
  if extrasOnly { queue.removeAll() }
  if let extras { queue.append(extras) }
  var nodes: [AXUIElement] = []
  while let n = queue.popLast() {
    var owner: pid_t = 0
    guard AXUIElementGetPid(n, &owner) == .success, owner == pid else { continue }
    if nodes.contains(where: { CFEqual($0, n) }) { continue }
    guard nodes.count < 1024 else { throw Failure(message: "unexpected AX tree") }
    nodes.append(n)
    if attribute(n, kAXRoleAttribute) as? String != kAXMenuRole,
      let children = attribute(n, kAXChildrenAttribute) as? [AXUIElement]
    { queue.append(contentsOf: children) }
  }
  return nodes
}

struct Control: Encodable {
  let role: String
  let subrole: String?
  let names: [String]
  let actions: [String]
  let expectedText: Bool
  init(_ node: AXUIElement) {
    role = attribute(node, kAXRoleAttribute) as? String ?? ""
    subrole = attribute(node, kAXSubroleAttribute) as? String
    let known: Set<String> = [
      "Shelf", "Train.txt", "Open Shelf", "Settings", "Shelf settings",
      "Last train", "Shelf width", "File format", "Plain text (UTF-8)", "Document text",
    ]
    names = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute]
      .compactMap { attribute(node, $0) as? String }.filter { known.contains($0) }
    expectedText = attribute(node, kAXValueAttribute) as? String == "Last train at six.\n"
    var a: CFArray?
    let code = AXUIElementCopyActionNames(node, &a)
    actions = code == .success ? a as? [String] ?? [] : []
  }
}

struct DockEntry: Encodable, Equatable {
  let subrole: String?
  let running: Bool?
}

@MainActor
func dockState(for app: NSRunningApplication) throws -> ([DockEntry], [CGRect]) {
  let processes = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.dock")
  guard processes.count == 1, let dock = processes.first, let url = app.bundleURL
  else { throw Failure(message: "cannot find the Dock or the app") }
  let path = url.resolvingSymlinksInPath().path
  let tree = try accessibleElements(dock.processIdentifier)
  let bar = tree.filter { attribute($0, kAXRoleAttribute) as? String == kAXListRole }
  let entries = tree.compactMap { n -> DockEntry? in
    guard attribute(n, kAXRoleAttribute) as? String == "AXDockItem",
      let item = attribute(n, kAXURLAttribute) as? URL,
      item.resolvingSymlinksInPath().path == path else { return nil }
    return DockEntry(
      subrole: attribute(n, kAXSubroleAttribute) as? String,
      running: attribute(n, "AXIsApplicationRunning") as? Bool)
  }
  return (entries, bar.compactMap { try? bounds($0) })
}

struct ViewOfApp: Encodable {
  let inspecting: String
  let controls: [Control]
  let extras: [Control]
  let dock: [DockEntry]
  let dockListFrames: [CGRect]
  @MainActor
  init(_ state: String, _ app: NSRunningApplication) throws {
    inspecting = state
    extras = try accessibleElements(app.processIdentifier, extrasOnly: true).map(Control.init)
    controls = try accessibleElements(app.processIdentifier).map(Control.init).filter {
      $0.role == kAXWindowRole || $0.expectedText || !$0.names.isEmpty
    }
    (dock, dockListFrames) = try dockState(for: app)
  }
}

@MainActor
func openTray(_ app: NSRunningApplication) async throws {
  let candidates = try accessibleElements(app.processIdentifier, extrasOnly: true)
    .filter {
      let c = Control($0)
      return [kAXButtonRole, kAXMenuBarItemRole].contains(c.role)
        && c.names.contains("Shelf") && c.actions.contains(kAXPressAction)
    }
  guard candidates.count == 1 else {
    try emit(["couldNotLocateOneStatusItem": candidates.count])
    return
  }
  let press = AXUIElementPerformAction(candidates[0], kAXPressAction as CFString)
  try emit(["press": press.rawValue])
  let end = ProcessInfo.processInfo.systemUptime + 5
  while true {
    let seen = try ViewOfApp("afterPress", app)
    if seen.controls.contains(where: { $0.names.contains("Settings") })
      || ProcessInfo.processInfo.systemUptime >= end
    {
      try emit(seen)
      return
    }
    try await Task.sleep(for: .milliseconds(100))
  }
}
