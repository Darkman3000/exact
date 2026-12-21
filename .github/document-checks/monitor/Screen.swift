import AppKit
import CoreGraphics

private struct Failure: Error {
  let message: String
}

private struct Display: Encodable {
  let id: Int
  let points: [Int]
  let pixels: [Int]
  let screen: [Double]
  let scale: Double
  let usable: CGRect
  let apps: [String: Int]
}

private func current(_ display: CGDirectDisplayID) throws -> CGDisplayMode {
  guard let mode = CGDisplayCopyDisplayMode(display) else {
    throw Failure(message: "no current mode")
  }
  return mode
}

private func set(_ display: CGDirectDisplayID, _ args: [String]) throws {
  guard !args.isEmpty else { return }
  guard let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] else {
    throw Failure(message: "no display modes")
  }
  let chosen: [CGDisplayMode]
  if args.count == 2, args[0] == "restore", let id = Int(args[1]) {
    chosen = modes.filter { Int($0.ioDisplayModeID) == id }
  } else if args.count == 3, args[0] == "to", let w = Int(args[1]), let h = Int(args[2]) {
    chosen = modes.filter {
      $0.width == w && $0.height == h && $0.pixelWidth == w && $0.pixelHeight == h
    }
  } else {
    throw Failure(message: "expected to W H or restore ID")
  }
  let active = try current(display).ioDisplayModeID
  guard !chosen.contains(where: { $0.ioDisplayModeID == active }) else { return }
  guard let best = chosen.max(by: { $0.refreshRate < $1.refreshRate }) else {
    throw Failure(message: "requested mode unavailable")
  }
  guard CGDisplaySetDisplayMode(display, best, nil) == .success else {
    throw Failure(message: "could not change mode")
  }
}

@main
private enum ScreenProbe {
  @MainActor static func main() throws {
    guard NSScreen.screens.count == 1 else { throw Failure(message: "need one test screen") }
    let apps = Dictionary(
      uniqueKeysWithValues: ["org.example.shelf", "com.exact.hello"].map {
        ($0, NSRunningApplication.runningApplications(withBundleIdentifier: $0).count)
      })
    let args = Array(CommandLine.arguments.dropFirst())
    if args.first == "to" && apps.values.contains(where: { $0 > 0 }) {
      throw Failure(message: "a test app is still open")
    }
    let display = CGMainDisplayID()
    try set(display, args)
    let mode = try current(display)
    let screen = NSScreen.screens[0]
    let reading = Display(
      id: Int(mode.ioDisplayModeID), points: [mode.width, mode.height],
      pixels: [mode.pixelWidth, mode.pixelHeight],
      screen: [Double(screen.frame.width), Double(screen.frame.height)],
      scale: Double(screen.backingScaleFactor), usable: screen.visibleFrame, apps: apps)
    FileHandle.standardOutput.write(try JSONEncoder().encode(reading) + Data([0x0a]))
    if args.first == "to" {
      // The window server reverts a process's display mode when that process exits.
      _ = FileHandle.standardInput.readDataToEndOfFile()
    }
  }
}
