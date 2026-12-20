// Open the signed app through Launch Services, as Finder would.
// Observe only the process that came back from opening that bundle.
import AppKit
import ApplicationServices

enum Step: String {
  case statusOnly, openInRunningApp, openOnLaunch, hello
}

struct Failure: Error {
  let message: String
}

struct Frame: Encodable, Equatable {
  let number: Int
  let bounds: [String: Double]
  let titleMatchesFile: Bool?
}

struct State: Encodable, Equatable {
  let launched: Bool
  let active: Bool
  let policy: String
  let displays: [Display]
  let windows: [Frame]
}

struct Sample: Encodable {
  let step: String
  let pid: Int32
  let ms: Int
  let state: State
}

struct Display: Encodable, Equatable {
  let scale: Double
  let frame: CGRect
  let usable: CGRect
}

@MainActor
func screens() -> [Display] {
  NSScreen.screens.map { Display(scale: $0.backingScaleFactor, frame: $0.frame, usable: $0.visibleFrame) }
}

@MainActor
private func freshUsableRects() throws -> [CGRect] {
  let pipe = Pipe()
  let observer = Process()
  observer.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
  observer.arguments = ["usable-frame"]
  observer.standardOutput = pipe
  try observer.run()
  let result = pipe.fileHandleForReading.readDataToEndOfFile()
  observer.waitUntilExit()
  try require(observer.terminationStatus == 0, "failed to read the screen")
  return try JSONDecoder().decode([CGRect].self, from: result)
}

private func modes() throws -> [[Int]] {
  guard let display = CGDisplayCopyAllDisplayModes(CGMainDisplayID(), nil) as? [CGDisplayMode]
  else { throw Failure(message: "no display modes") }
  let sizes = Set(display.map { [$0.width, $0.height, $0.pixelWidth, $0.pixelHeight] })
  return sizes.sorted { $0.lexicographicallyPrecedes($1) }
}

@MainActor
final class Visit {
  let began = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
  let bundle: URL
  var ms: Int { Int((clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - began) / 1_000_000) }
  init(_ at: URL) { bundle = at.resolvingSymlinksInPath() }

  func open(_ file: URL?, in current: NSRunningApplication? = nil) async throws -> NSRunningApplication {
    let app: NSRunningApplication = try await withCheckedThrowingContinuation { cont in
      let finish: @Sendable (NSRunningApplication?, Error?) -> Void = { app, error in
        if let app, error == nil { cont.resume(returning: app) }
        else { cont.resume(throwing: error ?? Failure(message: "no app")) }
      }
      let config = NSWorkspace.OpenConfiguration()
      config.addsToRecentItems = false
      config.createsNewApplicationInstance = current == nil
      if current == nil {
        config.arguments = ["-ApplePersistenceIgnoreState", "YES"]
      }
      if let file {
        NSWorkspace.shared.open([file], withApplicationAt: bundle, configuration: config, completionHandler: finish)
      } else {
        NSWorkspace.shared.openApplication(at: bundle, configuration: config, completionHandler: finish)
      }
    }
    guard app.bundleURL?.resolvingSymlinksInPath().path == bundle.path,
      current == nil || current?.processIdentifier == app.processIdentifier
    else { throw Failure(message: "Launch Services opened a different app") }
    return app
  }

  func state(of app: NSRunningApplication, file: URL?) throws -> State {
    guard !app.isTerminated,
      let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
    else { throw Failure(message: "cannot observe the app") }
    var windows: [Frame] = []
    for w in list where (w[kCGWindowOwnerPID as String] as? Int32) == app.processIdentifier {
      guard let layer = w[kCGWindowLayer as String] as? Int,
        let number = w[kCGWindowNumber as String] as? Int,
        let bounds = w[kCGWindowBounds as String] as? [String: Double]
      else { throw Failure(message: "missing window metadata") }
      if layer == 0 {
        let title = w[kCGWindowName as String] as? String
        let match = file.flatMap { path in title.map { $0 == path.lastPathComponent } }
        windows.append(Frame(number: number, bounds: bounds, titleMatchesFile: match))
      }
    }
    let policy: String
    switch app.activationPolicy {
    case .regular: policy = "regular"
    case .accessory: policy = "accessory"
    case .prohibited: policy = "prohibited"
    @unknown default: throw Failure(message: "unknown activation policy")
    }
    return State(launched: app.isFinishedLaunching, active: app.isActive, policy: policy, displays: screens(), windows: windows)
  }

  @discardableResult
  func settled(
    _ step: String, _ app: NSRunningApplication, _ policy: String, _ file: URL? = nil,
    verify: (ViewOfApp) -> Bool = { _ in true }, visible: (State) -> Bool
  ) async throws -> State {
    let end = ms + 15_000
    var since = ms
    var previous: State?
    while ms < end {
      let s = try state(of: app, file: file)
      let sample = Sample(step: step, pid: app.processIdentifier, ms: ms, state: s)
      if s != previous {
        try emit(sample)
        since = ms
        previous = s
      }
      if visible(s) && s.launched && s.policy == policy && ms - since >= 250 {
        let v = try ViewOfApp(step, app)
        let inDock = v.dock.contains { $0.running == true }
        let focused = inDock == (policy == "regular") && verify(v)
        let now = try state(of: app, file: file)
        let final = Sample(step: step, pid: app.processIdentifier, ms: ms, state: now)
        if now != s {
          try emit(final)
          previous = now
          since = ms
        } else if focused {
          try emit(final)
          try emit(v)
          try emit(["settled": step])
          if ["trayOnly", "firstSettings", "hello"].contains(step) {
            try emit(["usableAfter_" + step: freshUsableRects()])
          }
          return s
        }
      }
      try await Task.sleep(for: .milliseconds(step == "firstSettings" ? 8 : 25))
    }
    try emit(ViewOfApp(step, app))
    throw Failure(message: "\(step) never settled as \(policy)")
  }

  func measure(_ step: Step, _ app: NSRunningApplication, _ policy: String, _ file: URL? = nil) async throws {
    _ = try await settled(step.rawValue, app, policy, file) { s in
      switch step {
      case .statusOnly: return s.windows.isEmpty
      case .hello: return s.windows.count == 1 && s.active
      case .openInRunningApp, .openOnLaunch:
        let bounds = s.windows.first?.bounds
        let height = bounds?["Height"] ?? 0
        return s.windows.count == 1 && bounds?["Width"] == 720 && height >= 580
      }
    }
  }

  func quit(_ app: NSRunningApplication) async throws {
    guard app.terminate() else { throw Failure(message: "could not quit") }
    let end = ms + 10_000
    while !app.isTerminated {
      if ms >= end { throw Failure(message: "still running after Quit") }
      try await Task.sleep(for: .milliseconds(25))
    }
  }
}

func emit<T: Encodable>(_ value: T) throws {
  try FileHandle.standardOutput.write(contentsOf: JSONEncoder().encode(value) + Data([10]))
}

@main
enum CheckOpenedApp {
  @MainActor
  static func main() async {
    do { try await run() }
    catch {
      try? emit(["failed": String(describing: error)])
      exit(1)
    }
  }

  @MainActor
  static func run() async throws {
    let args = CommandLine.arguments
    if args.count == 2 && args[1] == "usable-frame" {
      _ = NSApplication.shared
      NSApp.setActivationPolicy(.prohibited)
      try emit(NSScreen.screens.map { $0.visibleFrame })
      return
    }
    guard args.count == 7, ["stock", "settings", "both"].contains(args[5]),
      ["hello", "sequence", "sizes", "files", "main"].contains(args[4]), ["regular", "accessory"].contains(args[3]) else {
      throw Failure(message: "expected apps directory, document, policy with a file open")
    }
    try require(NSRunningApplication.runningApplications(withBundleIdentifier: "org.example.shelf").isEmpty &&
      NSRunningApplication.runningApplications(withBundleIdentifier: "com.exact.hello").isEmpty, "previous visit is still running")
    _ = NSApplication.shared
    NSApp.setActivationPolicy(.prohibited)
    let apps = URL(fileURLWithPath: args[1], isDirectory: true)
    let file = URL(fileURLWithPath: args[2])
    let policy = args[3]
    try emit(["accessibility": AXIsProcessTrusted(), "screenRecording": CGPreflightScreenCaptureAccess()])

    try emit(["availableDisplays": modes()])
    let hello = Visit(apps.appendingPathComponent("Hello.app", isDirectory: true))
    if args[4] == "hello" {
      try await openExample(hello)
    } else {
      let shelf = Visit(apps.appendingPathComponent("Shelf.app", isDirectory: true))
      if args[4] == "sequence" {
        try await openInOrder(shelf, hello, file, policy)
      } else {
        let app = try await shelf.open(nil)
        let visit = Windows(shelf: shelf, app: app, file: file, policy: policy, namedSizes: args[5] != "stock")
        do {
          let output = URL(fileURLWithPath: args[6], isDirectory: true)
          try emit(["shelfBeganNS": shelf.began])
          try await visit.statusPopover(main: args[4] == "main")
          try await Camera.film(app, into: output) {
            switch args[4] {
            case "sizes": try await visit.sizes(hello)
            case "files":
              _ = try await visit.openSettings("firstSettings")
              try await visit.fileAndSettings()
            default: try await visit.mainWindow(hello)
            }
          }
        } catch {
          try await shelf.quit(app)
          throw error
        }
        try await shelf.quit(app)
      }
    }
    try emit(["finished": true])
  }

  @MainActor
  static func openExample(_ hello: Visit) async throws {
    try emit(["beforeHello": screens()])
    let example = try await hello.open(nil)
    defer { if !example.isTerminated { example.terminate() } }
    try await hello.measure(.hello, example, "regular")
    try await hello.quit(example)
  }

  @MainActor
  static func openInOrder(_ shelf: Visit, _ hello: Visit, _ file: URL, _ policy: String) async throws {
    let app = try await shelf.open(nil)
    defer { if !app.isTerminated { app.terminate() } }
    try await shelf.measure(.statusOnly, app, "accessory")
    let warm = try await shelf.open(file, in: app)
    try await shelf.measure(.openInRunningApp, warm, policy, file)
    try await shelf.quit(warm)

    let launched = try await shelf.open(file)
    defer { if !launched.isTerminated { launched.terminate() } }
    try await shelf.measure(.openOnLaunch, launched, policy, file)
    try await shelf.quit(launched)

    try await openExample(hello)

    let status = try await shelf.open(nil)
    defer { if !status.isTerminated { status.terminate() } }
    try await shelf.measure(.statusOnly, status, "accessory")
    try await openTray(status)
    try await shelf.quit(status)
  }
}
