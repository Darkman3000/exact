import AppKit
import ApplicationServices
import Carbon

func require(_ yes: Bool, _ why: String) throws {
  if !yes { throw Failure(message: why) }
}

func one<T>(_ items: [T], _ name: String) throws -> T {
  guard items.count == 1, let item = items.first
  else { throw Failure(message: "expected one \(name), got \(items.count)") }
  return item
}

func owner(_ node: AXUIElement) throws -> pid_t {
  var pid: pid_t = 0
  try require(AXUIElementGetPid(node, &pid) == .success && pid > 0, "no AX process")
  return pid
}

func press(_ node: AXUIElement, in pid: pid_t) throws {
  try require(owner(node) == pid && Control(node).actions.contains(kAXPressAction), "cannot press this control")
  try require(AXUIElementPerformAction(node, kAXPressAction as CFString) == .success, "press failed")
}

func trayActions(named name: String, in pid: pid_t) throws -> [AXUIElement] {
  try accessibleElements(pid, extrasOnly: true).filter {
    let c = Control($0)
    return c.names.contains(name) && c.actions.contains(kAXPressAction)
  }
}

@MainActor
func showTrayLink(_ title: String, in pid: pid_t) async throws -> AXUIElement {
  let visible = try trayActions(named: title, in: pid)
  if !visible.isEmpty { return try one(visible, title) }
  let deadline = ProcessInfo.processInfo.systemUptime + 3
  while true {
    let buttons = try trayActions(named: "Shelf", in: pid)
    let expired = ProcessInfo.processInfo.systemUptime >= deadline
    if expired || !buttons.isEmpty {
      let icon = try one(buttons, "status button")
      let box = try bounds(icon)
      let visible = !box.isEmpty && CGDisplayBounds(CGMainDisplayID()).contains(
        CGPoint(x: box.midX, y: box.midY))
      if visible || expired {
        try emit(visible ? ["clickStatus": box] : ["askOffscreenStatusToOpen": box])
        if visible { try await click(icon) }
        else { try press(icon, in: pid) }
        break
      }
    }
    try await Task.sleep(for: .milliseconds(50))
  }
  for _ in 1...100 {
    let choices = try trayActions(named: title, in: pid)
    if !choices.isEmpty { return try one(choices, title) }
    try await Task.sleep(for: .milliseconds(25))
  }
  throw Failure(message: "\(title) never appeared in the tray")
}

func window(containing control: (Control) -> Bool, in pid: pid_t) throws -> AXUIElement {
  var matches: [AXUIElement] = []
  for node in try accessibleElements(pid) where control(Control(node)) {
    guard let w = relatedElement(node, kAXWindowAttribute) else { continue }
    try require(owner(w) == pid, "wrong window owner")
    if !matches.contains(where: { CFEqual($0, w) }) { matches.append(w) }
  }
  return try one(matches, "window with that content")
}

func titleBarButton(_ attribute: String, of window: AXUIElement, in pid: pid_t) throws {
  guard let button = relatedElement(window, attribute) else { throw Failure(message: "no \(attribute)") }
  try press(button, in: pid)
}

func bounds(_ node: AXUIElement) throws -> CGRect {
  func value(_ key: String) throws -> AXValue {
    guard let v = attribute(node, key), CFGetTypeID(v) == AXValueGetTypeID()
    else { throw Failure(message: "missing \(key)") }
    return (v as! AXValue)
  }
  var pos = CGPoint.zero
  var size = CGSize.zero
  try require(AXValueGetValue(value(kAXPositionAttribute), .cgPoint, &pos), "no position")
  try require(AXValueGetValue(value(kAXSizeAttribute), .cgSize, &size), "no size")
  return CGRect(origin: pos, size: size)
}

extension Frame {
  func rect() throws -> CGRect {
    guard let result = CGRect(dictionaryRepresentation: bounds as CFDictionary)
    else { throw Failure(message: "invalid window bounds") }
    return result
  }
}

func ask(_ node: AXUIElement, toMinimize minimized: Bool) throws {
  let rc = AXUIElementSetAttributeValue(node, kAXMinimizedAttribute as CFString, NSNumber(value: minimized))
  try require(rc == .success, "could not restore the window")
}

@MainActor
func commandTab(from front: NSRunningApplication) throws {
  func key(_ code: Int, _ down: Bool, _ command: Bool) throws -> CGEvent {
    guard let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(code), keyDown: down)
    else { throw Failure(message: "cannot make a key event") }
    event.flags = command ? .maskCommand : []
    return event
  }
  let events = try [
    key(kVK_Command, true, true), key(kVK_Tab, true, true),
    key(kVK_Tab, false, true), key(kVK_Command, false, false),
  ]
  try require(CGPreflightPostEventAccess() && NSWorkspace.shared.frontmostApplication == front, "wrong shortcut recipient")
  for event in events { event.post(tap: .cghidEventTap) }
}

func hit(_ control: AXUIElement, at point: CGPoint) throws {
  let pid = try owner(control)
  try require(CGPreflightPostEventAccess() && CGDisplayBounds(CGMainDisplayID()).contains(point), "cannot post here")
  var hit: AXUIElement?
  try require(AXUIElementCopyElementAtPosition(
    AXUIElementCreateSystemWide(), Float(point.x), Float(point.y), &hit) == .success, "no AX hit")
  for _ in 0..<20 {
    guard let node = hit, try owner(node) == pid else { break }
    if CFEqual(node, control) { return }
    hit = relatedElement(node, kAXParentAttribute)
  }
  throw Failure(message: "something else covers the click target")
}

struct Input: Encodable {
  let mouse: String
  let name: String
  let point: CGPoint
  let ns: UInt64
}

@MainActor
func click(_ node: AXUIElement, titleBar: Bool = false) async throws {
  let frame = try bounds(node)
  let point = CGPoint(x: frame.midX, y: titleBar ? frame.minY + 12 : frame.midY)
  let name = Control(node).names.first ?? "window"
  func mouse(_ kind: CGEventType) throws -> CGEvent {
    guard let e = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: point, mouseButton: .left)
    else { throw Failure(message: "cannot make a click") }
    e.setIntegerValueField(.mouseEventClickState, value: 1)
    return e
  }
  try hit(node, at: point)
  try mouse(.mouseMoved).post(tap: .cghidEventTap)
  try await Task.sleep(for: .milliseconds(100))
  try hit(node, at: point)
  let up = try mouse(.leftMouseUp)
  let down = try mouse(.leftMouseDown)
  do {
    defer {
      up.timestamp = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
      up.post(tap: .cghidEventTap)
    }
    down.post(tap: .cghidEventTap)
    try emit(Input(mouse: "down", name: name, point: point, ns: down.timestamp))
    try await Task.sleep(for: .milliseconds(90))
  }
  try emit(Input(mouse: "up", name: name, point: point, ns: up.timestamp))
}

enum Edge { case right, bottom }

@MainActor
func drag(_ edge: Edge, by delta: CGFloat, window: AXUIElement, frame: Frame) async throws {
  let box = try frame.rect()
  let pid = try owner(window)
  try require(bounds(window) == box && CGPreflightPostEventAccess(), "cannot locate the resize edge")
  let right = edge == .right
  let at = right ? CGPoint(x: box.maxX - 2, y: box.midY) : CGPoint(x: box.midX, y: box.maxY - 2)
  func event(_ kind: CGEventType, _ offset: CGFloat) throws -> CGEvent {
    let point = CGPoint(x: at.x + (right ? offset : 0), y: at.y + (right ? 0 : offset))
    try require(CGDisplayBounds(CGMainDisplayID()).contains(point), "drag would leave the display")
    guard let mouse = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: point, mouseButton: .left)
    else { throw Failure(message: "cannot make a mouse event") }
    return mouse
  }

  let move = try event(.mouseMoved, 0)
  let down = try event(.leftMouseDown, 0)
  let events = try (1...12).map { try event(.leftMouseDragged, delta * CGFloat($0) / 12) }
  let up = try event(.leftMouseUp, delta)
  move.post(tap: .cghidEventTap)
  try await Task.sleep(for: .milliseconds(100))

  try require(owner(window) == pid, "window changed")
  try hit(window, at: at)
  defer { up.post(tap: .cghidEventTap) }
  down.post(tap: .cghidEventTap)
  for e in events {
    try await Task.sleep(for: .milliseconds(17))
    e.post(tap: .cghidEventTap)
  }
  try await Task.sleep(for: .milliseconds(30))
}

@MainActor
func leaveRoomToResize(_ window: AXUIElement) throws {
  var corner = CGPoint(x: 40, y: 40)
  guard let pos = AXValueCreate(.cgPoint, &corner),
    AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, pos) == .success
  else { throw Failure(message: "cannot position the window") }
}
