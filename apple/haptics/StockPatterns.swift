import Foundation

@MainActor
struct LinkedHapticPatterns {
  private let bindings: [String: String]
  private let player: PatternPlayback?

  init(info: [String: Any] = Bundle.main.infoDictionary ?? [:]) {
    bindings = info["ExactHapticPatterns"] as? [String: String] ?? [:]
    player =
      bindings.isEmpty
      ? nil
      : PatternPlayback(includesAudio: info["ExactHapticAudio"] as? Bool == true)
  }

  var isSupported: Bool { player?.isSupported == true }

  func stop() { player?.stop() }

  func play(_ cue: HapticCue, fallback: @escaping @MainActor () -> Void) {
    guard let player else { return fallback() }
    player.play(bindings[cue.patternKey], fallback: fallback)
  }
}
