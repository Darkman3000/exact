import Foundation

/// Keep registrations paired with their center, including workspace notifications.
final class WorldObservers<View: AnyObject & Sendable> {
  private weak var view: View?
  private var registrations: [(NotificationCenter, NSObjectProtocol)] = []

  init(_ view: View) { self.view = view }

  @MainActor func observe(
    _ name: Notification.Name, _ object: Any? = nil, in center: NotificationCenter = .default,
    apply: @escaping @MainActor (View) -> Void
  ) {
    let token = center.addObserver(forName: name, object: object, queue: .main) { [weak view] _ in
      guard let view else { return }
      MainActor.assumeIsolated { apply(view) }
    }
    registrations.append((center, token))
  }

  deinit {
    for (center, token) in registrations { center.removeObserver(token) }
  }
}
