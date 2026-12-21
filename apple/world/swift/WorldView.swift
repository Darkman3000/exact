// UIKit host view for an embedded exact3 GPU World (`CAMetalLayer`, LLP 1187.000,
// LLP 1225.004 D2-D4).
//
// Owns zero global state; every handle belongs to one WorldView instance and is
// released deterministically in `deinit`. All rendering and simulation run on
// the dedicated Rust world frame thread through `exact_world_*` C ABI.

import QuartzCore
import UIKit

/// A single projected 3D anchor delivered from the world frame thread.
struct WorldAnchor: Equatable {
  let id: UInt32
  let screenX: Float
  let screenY: Float
  let depth: Float
  let visible: Bool
}

/// Native UIKit view hosting a 3D/2D `exact-game` world on a `CAMetalLayer`.
@MainActor
class WorldView: UIView, WorldGamepadHost {
  override class var layerClass: AnyClass { CAMetalLayer.self }

  var metalLayer: CAMetalLayer { layer as! CAMetalLayer }

  /// Declared surface name routed to `exactSurface(<name>)` and `postMessage(..., <name>)`.
  var surfaceName = ""

  /// Called on the main thread when a fresher coalesced HUD JSON record arrives.
  var onRecord: ((String) -> Void)?

  /// Called on the main thread when projected 3D anchor coordinates update.
  var onAnchors: (([WorldAnchor]) -> Void)?

  /// Called on the main thread when the world reports a refusal; if the world
  /// ended, `failure` holds the terminal reason and no more records follow.
  var onRefusal: ((String) -> Void)?

  /// Set when the mount failed or the world ended; the view does not silently
  /// retry a failed mount.
  private let outputs = WorldOutputs()
  var failure: String? { outputs.failure }

  /// Cumulative frames presented while visible, answered by `exact-game-mount`.
  var frameCount: UInt64 {
    guard let handle else { return 0 }
    return exact_world_frame_count(handle)
  }

  private(set) var handle: OpaquePointer?
  private let audio = WorldAudioController()
  private var lifecycleObservers: WorldObservers<WorldView>?
  private var gamepads = WorldGamepadMount()
  private var gamepadFocus: WorldObservers<WorldView>?
  private var gamepadVisibility: [NSKeyValueObservation] = []
  private var sceneFocused = true
  private var suspended = false
  var acceptsInput: Bool { window != nil && sceneFocused && !suspended }
  private weak var activeTouch: UITouch?
  private var lastSafeArea: UIEdgeInsets = .zero
  private var sentSafeArea: Bool = false
  private var memoryPressure: UInt8 = 0
  private var thermalPressure: UInt8 = 0
  private var sentPressure: Bool = false
  private var anchorBuffer = [ExactWorldAnchor](
    repeating: ExactWorldAnchor(id: 0, screen_x: 0, screen_y: 0, depth: 0, visible: false),
    count: 128
  )
  private var feedback: HapticFeedback?
  private var lastDrawableSize: CGSize = .zero
  private var lastScale: CGFloat = 0

  override init(frame: CGRect) {
    super.init(frame: frame)
    precondition(exact_snapshot_admits_canvas())
    isMultipleTouchEnabled = true
    isOpaque = true
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("WorldView is instantiated programmatically")
  }

  deinit {
    audio.stopSync()
    if let h = handle {
      exact_world_close(h)
    }
  }

  private static func currentThermalLevel() -> UInt8 {
    switch ProcessInfo.processInfo.thermalState {
    case .nominal: return 0
    case .fair: return 1
    case .serious: return 2
    case .critical: return 3
    @unknown default: return 0
    }
  }

  /// Mounts the underlying Rust world frame thread onto this view's `CAMetalLayer`.
  func mountIfNeeded() {
    guard !surfaceName.isEmpty else { return }
    guard handle == nil, failure == nil else { return }
    let scale = max(window?.screen.scale ?? traitCollection.displayScale, 1.0)
    let widthPx = max(UInt32((bounds.width * scale).rounded()), 1)
    let heightPx = max(UInt32((bounds.height * scale).rounded()), 1)
    let mounted = mountWorld(
      surfaceName, metalLayer, width: widthPx, height: heightPx, scale: scale, saves: .container
    ) { [weak self] in self?.drainWorldOutputs() }
    handle = mounted
    if !exact_world_ended(mounted) {
      thermalPressure = Self.currentThermalLevel()
      pushSafeArea(force: true)
      pushPressure(force: true)
    }
    drainWorldOutputs()
  }

  private func pushSafeArea(force: Bool = false) {
    guard let handle else { return }
    let insets = safeAreaInsets
    if !force && sentSafeArea && insets == lastSafeArea { return }
    lastSafeArea = insets
    sentSafeArea = true
    exact_world_set_safe_area(
      handle,
      Float(insets.top),
      Float(insets.right),
      Float(insets.bottom),
      Float(insets.left)
    )
  }

  private func pushPressure(force: Bool = false) {
    guard let handle else { return }
    let nextThermal = Self.currentThermalLevel()
    if !force && sentPressure && nextThermal == thermalPressure { return }
    thermalPressure = nextThermal
    sentPressure = true
    _ = exact_world_set_pressure(handle, memoryPressure, thermalPressure)
  }

  /// Releases a Contract `postMessage(text, surface)` command to the world thread.
  @discardableResult
  func postMessage(_ text: String) -> Bool {
    guard let handle else { return false }
    let bytes = Array(text.utf8)
    return bytes.withUnsafeBufferPointer { buf in
      exact_world_post_message(handle, buf.baseAddress, buf.count)
    }
  }

  func drainWorldOutputs() {
    if let handle {
      if gamepads.attachIfReady(self) { syncGamepads() }
      audio.attachIfReady(worldHandle: handle, active: acceptsInput)
    }
    drainSurfaceRecord()
    drainAnchors()
    drainHaptics()
    drainRefusals()
  }

  /// Logs each refusal the world reports; a world that ended is closed, and
  /// its last refusal is the failure the view keeps (reported at most once on terminal end).
  func drainRefusals() {
    guard let handle else { return }
    let reasons = outputs.takeRefusals(handle) { reason in
      NSLog("Exact refused: world %@: %@", surfaceName, reason)
    } retire: {
      audio.stop()
      feedback?.stop()
      self.handle = nil
      lifecycleObservers = nil
      gamepadFocus = nil
      gamepadVisibility.removeAll()
      gamepads = WorldGamepadMount()
      forgetTouches()
    }
    for reason in reasons { onRefusal?(reason) }
  }

  func drainSurfaceRecord() {
    if let handle, let json = outputs.takeRecord(handle) {
      onRecord?(json)
    }
  }

  func drainAnchors() {
    guard let handle else { return }
    let count = anchorBuffer.withUnsafeMutableBufferPointer { buf in
      exact_world_take_anchors(handle, buf.baseAddress, buf.count)
    }
    guard count > 0 else { return }
    let anchors = anchorBuffer.prefix(count).map { raw in
      WorldAnchor(
        id: raw.id,
        screenX: raw.screen_x,
        screenY: raw.screen_y,
        depth: raw.depth,
        visible: raw.visible
      )
    }
    onAnchors?(anchors)
  }

  func drainHaptics() {
    guard let handle else { return }
    withUnsafeTemporaryAllocation(of: ExactWorldHaptic.self, capacity: 32) { buffer in
      let count = exact_world_take_haptics(handle, buffer.baseAddress, buffer.count)
      guard count > 0, acceptsInput else { return }
      if feedback == nil { feedback = HapticFeedback() }
      for cue in buffer.prefix(count) {
        guard let kind = HapticCue(world: cue.kind) else { continue }
        let intensity = CGFloat(min(max(cue.intensity, 0), 1))
        feedback?.play(kind, in: self, intensity: intensity)
      }
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let scale = max(window?.screen.scale ?? traitCollection.displayScale, 1.0)
    let widthPx = max(UInt32((bounds.width * scale).rounded()), 1)
    let heightPx = max(UInt32((bounds.height * scale).rounded()), 1)
    let nextSize = CGSize(width: CGFloat(widthPx), height: CGFloat(heightPx))
    if nextSize != lastDrawableSize || scale != lastScale {
      lastDrawableSize = nextSize
      lastScale = scale
      metalLayer.contentsScale = scale
      if let handle {
        exact_world_resize(handle, widthPx, heightPx, Float(scale))
      }
    }
    pushSafeArea()
  }

  override func safeAreaInsetsDidChange() {
    super.safeAreaInsetsDidChange()
    pushSafeArea()
  }

  private func updateActivity() {
    if !acceptsInput {
      forgetTouches()
      feedback?.stop()
    }
    audio.setActive(acceptsInput)
    syncGamepads()
  }

  private func setFocused(_ next: Bool) {
    guard sceneFocused != next else { return }
    sceneFocused = next
    if let handle { exact_world_set_focus(handle, next) }
    updateActivity()
  }

  private func setSuspended(_ next: Bool) {
    guard suspended != next else { return }
    suspended = next
    if !next && memoryPressure > 0 {
      memoryPressure = 0
      pushPressure(force: true)
    }
    if let handle { exact_world_set_suspended(handle, next) }
    updateActivity()
  }

  private func installLifecycleObservers(for window: UIWindow) {
    let observers = WorldObservers(self)
    let scene = window.windowScene
    if let scene {
      setSuspended(scene.activationState == .background)
      setFocused(scene.activationState == .foregroundActive)
    }
    let entries: [(Notification.Name, Notification.Name, @MainActor (WorldView) -> Void)] = [
      (
        UIScene.willDeactivateNotification, UIApplication.willResignActiveNotification,
        { $0.setFocused(false) }
      ),
      (
        UIScene.didEnterBackgroundNotification, UIApplication.didEnterBackgroundNotification,
        { $0.setSuspended(true) }
      ),
      (
        UIScene.willEnterForegroundNotification, UIApplication.willEnterForegroundNotification,
        { $0.setSuspended(false) }
      ),
      (
        UIScene.didActivateNotification, UIApplication.didBecomeActiveNotification,
        { $0.setFocused(true) }
      ),
    ]
    for (sceneName, appName, apply) in entries {
      observers.observe(scene == nil ? appName : sceneName, scene, apply: apply)
    }
    observers.observe(ProcessInfo.thermalStateDidChangeNotification) { $0.pushPressure(force: true) }
    observers.observe(UIApplication.didReceiveMemoryWarningNotification) {
      $0.memoryPressure = 2
      $0.pushPressure(force: true)
    }
    lifecycleObservers = observers
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    feedback?.moved(to: window)
    gamepadFocus = nil
    gamepadVisibility.removeAll()
    lifecycleObservers = nil
    if let window {
      mountIfNeeded()
      if let handle {
        exact_world_set_visible(handle, true)
        if !sceneFocused { exact_world_set_focus(handle, false) }
        if suspended { exact_world_set_suspended(handle, true) }
      }
      installLifecycleObservers(for: window)
      setNeedsLayout()
    } else if let handle {
      exact_world_set_visible(handle, false)
    }
    updateActivity()
  }

  func forgetTouches() {
    activeTouch = nil
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    if acceptsInput, activeTouch == nil, let primary = touches.first {
      activeTouch = primary
      forwardTouch(primary, phase: 0, event: event)
    }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let primary = activeTouch, touches.contains(primary) else { return }
    forwardTouch(primary, phase: 1, event: event)
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let primary = activeTouch, touches.contains(primary) else { return }
    forwardTouch(primary, phase: 2, event: event)
    activeTouch = nil
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let primary = activeTouch, touches.contains(primary) else { return }
    forwardTouch(primary, phase: 3, event: event)
    activeTouch = nil
  }

  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    if !forwardPresses(presses, down: true, timestamp: event?.timestamp ?? 0) {
      super.pressesBegan(presses, with: event)
    }
  }

  override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    if !forwardPresses(presses, down: false, timestamp: event?.timestamp ?? 0) {
      super.pressesEnded(presses, with: event)
    }
  }

  override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    if !forwardPresses(presses, down: false, timestamp: event?.timestamp ?? 0) {
      super.pressesCancelled(presses, with: event)
    }
  }

  private func forwardTouch(_ touch: UITouch, phase: UInt8, event: UIEvent?) {
    guard let handle else { return }
    let samples = event?.coalescedTouches(for: touch) ?? [touch]
    for sample in samples {
      let pt = sample.location(in: self)
      let timestamp = sample.timestamp > 0 ? sample.timestamp : (event?.timestamp ?? 0)
      exact_world_pointer(handle, phase, Double(pt.x), Double(pt.y), timestamp)
    }
  }

  private func forwardPresses(_ presses: Set<UIPress>, down: Bool, timestamp: TimeInterval) -> Bool
  {
    guard let handle else { return false }
    var handled = false
    for press in presses {
      guard let key = press.key else { continue }
      let usage = UInt32(key.keyCode.rawValue)
      if exact_world_key_usage(handle, usage, down, timestamp) {
        handled = true
      } else {
        let chars = key.charactersIgnoringModifiers
        if !chars.isEmpty {
          let bytes = Array(chars.utf8)
          bytes.withUnsafeBufferPointer { buf in
            exact_world_key(handle, buf.baseAddress, buf.count, down, timestamp)
          }
          handled = true
        }
      }
    }
    return handled
  }

  private func syncGamepads() {
    guard let input = gamepads.input else { return }
    if gamepadFocus == nil, let window {
      for view in sequence(first: self as UIView, next: { $0.superview }) {
        gamepadVisibility.append(
          view.observe(\.isHidden) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.syncGamepads() }
          })
      }
      let names = [UIWindow.didBecomeKeyNotification, UIWindow.didResignKeyNotification]
      let observers = WorldObservers(self)
      for name in names { observers.observe(name, window) { $0.syncGamepads() } }
      gamepadFocus = observers
    }
    let active =
      acceptsInput && window?.isKeyWindow == true
      && (window?.windowScene?.activationState ?? .foregroundActive) == .foregroundActive
      && !sequence(first: self as UIView, next: { $0.superview }).contains { $0.isHidden }
    input.setActive(active, running: window != nil && !suspended)
  }
}
