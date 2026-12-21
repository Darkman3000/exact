import Foundation
import QuartzCore

private final class WorldWake {
  let source = DispatchSource.makeUserDataAddSource(queue: .main)

  init(_ drain: @escaping @MainActor @Sendable () -> Void) {
    source.setEventHandler { MainActor.assumeIsolated { drain() } }
    source.resume()
  }

  deinit { source.cancel() }
}

enum WorldSaveScope { case container, bundle }

private func saveDirectory(_ scope: WorldSaveScope) -> String {
  let files = FileManager.default
  guard let support = try? files.url(
    for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
  else {
    NSLog("Exact refused: no Application Support directory; world saves are not kept")
    return ""
  }
  let root = support.appendingPathComponent("exact-worlds", isDirectory: true)
  switch scope {
  case .container: return root.path
  case .bundle:
    let bundleId = (Bundle.main.bundleIdentifier ?? "exact.world").map {
      $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "." || $0 == "-" || $0 == "_") ? $0 : "_"
    }
    let dir = root.appendingPathComponent(String(bundleId), isDirectory: true)
    try? files.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir.path
  }
}

/// The C ABI always returns a handle. A refused mount returns an ended handle
/// that owns the retained wake until close, just like a live mount.
@MainActor func mountWorld(
  _ name: String, _ layer: CAMetalLayer, width: UInt32, height: UInt32,
  scale: CGFloat, saves: WorldSaveScope, drain: @escaping @MainActor @Sendable () -> Void
) -> OpaquePointer {
  var name = name
  var path = saveDirectory(saves)
  let wake = Unmanaged.passRetained(WorldWake(drain)).toOpaque()
  return name.withUTF8 { surface in
    path.withUTF8 { dir in
      exact_world_mount(
        surface.baseAddress, surface.count, dir.isEmpty ? nil : dir.baseAddress, dir.count,
        Unmanaged.passUnretained(layer).toOpaque(), width, height, Float(scale), UInt(bitPattern: wake),
        { token in
          let raw = UnsafeRawPointer(bitPattern: token)!
          Unmanaged<WorldWake>.fromOpaque(raw).takeUnretainedValue().source.add(data: 1)
        },
        { token in
          let raw = UnsafeRawPointer(bitPattern: token)!
          Unmanaged<WorldWake>.fromOpaque(raw).release()
        })!
    }
  }
}

@MainActor final class WorldOutputs {
  private var record: [UInt8] = []
  private var refusal: [UInt8] = []
  private var last: String?
  private(set) var failure: String?

  func releaseBuffers() {
    record = []
    refusal = []
  }

  func takeRecord(_ handle: OpaquePointer) -> String? {
    if record.isEmpty { record = [UInt8](repeating: 0, count: 65_536) }
    let n = record.withUnsafeMutableBufferPointer {
      exact_world_take_record(handle, $0.baseAddress, $0.count)
    }
    return n > 0 ? String(decoding: record.prefix(n), as: UTF8.self) : nil
  }

  func takeRefusals(
    _ handle: OpaquePointer, log: (String) -> Void = { _ in }, retire: () -> Void
  ) -> [String] {
    guard failure == nil else { return [] }
    if refusal.isEmpty { refusal = [UInt8](repeating: 0, count: 4_096) }
    var reasons: [String] = []
    func collect() {
      while true {
        let n = refusal.withUnsafeMutableBufferPointer {
          exact_world_take_refusal(handle, $0.baseAddress, $0.count)
        }
        guard n > 0 else { return }
        let message = String(decoding: refusal.prefix(n), as: UTF8.self)
        last = message
        reasons.append(message)
        log(message)
      }
    }
    let endedBefore = exact_world_ended(handle)
    collect()
    if endedBefore || exact_world_ended(handle) {
      // The frame thread can publish its last refusal just as it stops.
      collect()
      let terminal = last ?? "the world ended"
      failure = terminal
      releaseBuffers()
      retire()
      exact_world_close(handle)
      if reasons.isEmpty { reasons.append(terminal) }
    }
    return reasons
  }
}
