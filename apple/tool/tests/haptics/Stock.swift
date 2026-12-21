import Foundation

enum HapticCue: String {
  case rigid = "impact-rigid"
  case success
  var patternKey: String { rawValue }
}

@MainActor
final class PatternPlayback {
  let isSupported = true
  private var played = false

  init(includesAudio: Bool) {
    precondition(includesAudio)
  }

  func play(_ resource: String?, fallback: @escaping @MainActor () -> Void) {
    guard let resource else { return fallback() }
    precondition(resource == "haptics/snap.ahap")
    played = true
  }

  func stop() { precondition(played) }
}

@main
struct Stock {
  @MainActor static func main() {
    let plain = LinkedHapticPatterns(info: [:])
    precondition(!plain.isSupported)
    let patterns = LinkedHapticPatterns(info: [
      "ExactHapticPatterns": ["impact-rigid": "haptics/snap.ahap"],
      "ExactHapticAudio": true,
    ])
    precondition(patterns.isSupported)
    patterns.play(.rigid) { fatalError("lost custom binding") }
    var fallback = false
    patterns.play(.success) { fallback = true }
    precondition(fallback)
    patterns.stop()
  }
}
