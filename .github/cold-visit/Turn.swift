import UIKit

@main
final class App: UIResponder, UIApplicationDelegate {}

final class Scene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    UIDevice.current.beginGeneratingDeviceOrientationNotifications()
    let window = UIWindow(windowScene: scene)
    window.rootViewController = Gauge()
    window.makeKeyAndVisible()
    self.window = window
  }
}

final class Gauge: UIViewController {
  private let note = UILabel()
  private let corners = [UIView(), UIView(), UIView()]

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .black
    note.textColor = .white
    note.font = .monospacedSystemFont(ofSize: 23, weight: .medium)
    note.textAlignment = .center
    note.numberOfLines = 0
    note.isAccessibilityElement = true
    for (corner, color) in zip(corners, [UIColor.red, .green, .cyan]) {
      corner.backgroundColor = color
      view.addSubview(corner)
    }
    let surface = TouchPad(frame: view.bounds)
    surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    surface.isOpaque = false
    surface.isUserInteractionEnabled = true
    surface.isAccessibilityElement = true
    surface.accessibilityIdentifier = "last-touch"
    surface.numberOfLines = 0
    surface.textAlignment = .center
    surface.textColor = .white
    surface.font = .monospacedSystemFont(ofSize: 20, weight: .medium)
    surface.text = "Drag here"
    view.addSubview(surface)
    view.addSubview(note)
    NotificationCenter.default.addObserver(
      self, selector: #selector(turned), name: UIDevice.orientationDidChangeNotification,
      object: nil)
  }

  @objc private func turned() {
    view.setNeedsLayout()
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let insets = view.safeAreaInsets
    let safe = view.bounds.inset(by: insets)
    note.frame = safe.divided(atDistance: safe.height / 2, from: .minYEdge).slice
    let pose = view.window?.windowScene?.effectiveGeometry.interfaceOrientation ?? .unknown
    let size = "\(Int(view.bounds.width))-\(Int(view.bounds.height))"
    let held = UIDevice.current.orientation.rawValue
    let right = pose.isLandscape ? "-right-\(Int(insets.right))" : ""
    let label = "\(pose.rawValue)-\(size)\(right)-held-\(held)"
    let edges = [insets.top, insets.left, insets.bottom, insets.right].map { Int($0) }
    note.accessibilityIdentifier = label
    var scale = traitCollection.displayScale
    if let screen = view.window?.windowScene?.screen {
      scale = screen.scale
      let space = screen.fixedCoordinateSpace
      let points = [
        CGPoint.zero, CGPoint(x: 1, y: 0), CGPoint(x: 0, y: 1),
        CGPoint(x: view.bounds.maxX, y: view.bounds.maxY),
      ]
      let fixed = points.map { view.convert($0, to: space) }
      let data: [String: Any] = [
        "points": fixed.map { [$0.x, $0.y] },
        "display": [space.bounds.width, space.bounds.height],
        "panel": [view.bounds.width, view.bounds.height],
        "scale": scale, "safe": edges, "scene": pose.rawValue, "held": held,
      ]
      if let json = try? JSONSerialization.data(withJSONObject: data, options: .sortedKeys) {
        note.accessibilityValue = String(decoding: json, as: UTF8.self)
      }
    }
    note.text = """
      Interface \(pose.rawValue), device \(held)
      \(size) at \(scale)×
      Insets \(edges)
      """
    let b = safe.insetBy(dx: 24, dy: 24)
    let centers = [
      CGPoint(x: b.minX, y: b.minY), CGPoint(x: b.maxX, y: b.minY),
      CGPoint(x: b.minX, y: b.maxY),
    ]
    for (corner, center) in zip(corners, centers) {
      corner.bounds = CGRect(x: 0, y: 0, width: 16, height: 16)
      corner.center = center
    }
  }
}

final class TouchPad: UILabel {
  private var samples = [(point: CGPoint, time: TimeInterval)]()

  private func show(_ title: String, _ data: [String: Any]) {
    text = title
    if let json = try? JSONSerialization.data(withJSONObject: data) {
      accessibilityLabel = String(decoding: json, as: UTF8.self)
    }
  }

  private func record(_ touches: Set<UITouch>, _ event: UIEvent?) {
    guard let touch = touches.first else { return }
    for t in event?.coalescedTouches(for: touch) ?? [touch] {
      samples.append((t.location(in: self), t.timestamp))
    }
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    samples.removeAll(keepingCapacity: true)
    record(touches, event)
    if let first = samples.first { show("Touch down", ["down": first.time]) }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    record(touches, event)
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    record(touches, event)
    guard let a = samples.first, let b = samples.last else { return }
    // Exclude time spent holding either endpoint.
    let takeoff = samples.prefix(while: { $0.point == a.point }).last ?? a
    let arrival = samples.first { $0.point == b.point } ?? b
    let moving = arrival.time - takeoff.time
    let path = "\(Int(a.point.x)),\(Int(a.point.y)) → \(Int(b.point.x)),\(Int(b.point.y))"
    show(
      "\(path)\n\(Int((moving * 1000).rounded())) ms", [
      "from": [Double(a.point.x), Double(a.point.y)],
      "to": [Double(b.point.x), Double(b.point.y)],
      "began": a.time, "ended": b.time, "count": samples.count,
      "moving": moving,
    ])
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    show("Touch canceled", ["canceled": ProcessInfo.processInfo.systemUptime])
  }
}
