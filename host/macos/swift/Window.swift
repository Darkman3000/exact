import AppKit

let macLaunchAppearance: NSAppearance? = {
  let args = ProcessInfo.processInfo.arguments
  guard let i = args.firstIndex(of: "--exact-appearance"), i + 1 < args.count else { return nil }
  switch args[i + 1].lowercased() {
  case "dark": return NSAppearance(named: .darkAqua)
  case "light": return NSAppearance(named: .aqua)
  default: return nil
  }
}()

extension ExactWindow {
  static let headless = ProcessInfo.processInfo.arguments.contains("--exact-background")
  private static let options =
    Bundle.main.object(forInfoDictionaryKey: "ExactWindow") as? [String: Any] ?? [:]
  private static let launch = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)

  private static func length(_ option: String, _ fallback: Double) -> Double {
    let declared = options[option] as? Double ?? fallback
    guard let raw = launch["ExactWindow" + option.capitalized] as? String else { return declared }
    guard let value = UInt16(raw), value > 0 else {
      fatalError("ExactWindow\(option.capitalized) must be an integer from 1 to 65535")
    }
    return max(Double(value), options["min" + option.capitalized] as? Double ?? 1)
  }

  static let openingRect = NSRect(
    x: 0, y: 0, width: length("width", 900), height: length("height", 640))
  private static let minimumContentSize = NSSize(
    width: options["minWidth"] as? Double ?? 320, height: options["minHeight"] as? Double ?? 240)

  convenience init(title: String, contentRect: NSRect, style: StyleMask, named: Bool) {
    self.init(contentRect: contentRect, styleMask: style, backing: .buffered, defer: Self.headless)
    self.title = title
    backgroundColor = .windowBackgroundColor
    if named { contentMinSize = Self.minimumContentSize }
    if let macLaunchAppearance { appearance = macLaunchAppearance }
    // Automatic restoration can stall scrolling on the window server.
    // ARC owns the window and the session builds its key-view loop on demand.
    (isRestorable, isReleasedWhenClosed, autorecalculatesKeyViewLoop) = (false, false, false)
    if named, Self.launch["ExactWindowPosition"] as? String == "topLeft",
      let screen = screen ?? NSScreen.main
    {
      let rect = screen.visibleFrame
      setFrameTopLeftPoint(NSPoint(x: rect.minX, y: rect.maxY))
    } else {
      center()
    }
  }
}
