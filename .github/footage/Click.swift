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

struct Failure: Error {
  let message: String
}

func emit<T: Encodable>(_ value: T) throws {
  try FileHandle.standardOutput.write(contentsOf: JSONEncoder().encode(value) + Data([10]))
}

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

func post(_ event: CGEvent) {
  event.timestamp = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
  event.post(tap: .cghidEventTap)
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
func click(_ node: AXUIElement, _ name: String) async throws {
  let frame = try bounds(node)
  let point = CGPoint(x: frame.midX, y: frame.midY)
  func mouse(_ kind: CGEventType) throws -> CGEvent {
    guard let e = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: point, mouseButton: .left)
    else { throw Failure(message: "cannot make a click") }
    e.setIntegerValueField(.mouseEventClickState, value: 1)
    return e
  }
  try hit(node, at: point)
  try post(mouse(.mouseMoved))
  try await Task.sleep(for: .milliseconds(100))
  try hit(node, at: point)
  let up = try mouse(.leftMouseUp)
  let down = try mouse(.leftMouseDown)
  do {
    defer { post(up) }
    post(down)
    try emit(Input(mouse: "down", name: name, point: point, ns: down.timestamp))
    try await Task.sleep(for: .milliseconds(90))
  }
  try emit(Input(mouse: "up", name: name, point: point, ns: up.timestamp))
}
