import ObjectiveC
import UIKit

private func measureButton(
  _ context: UnsafeMutableRawPointer?, _ style: UInt32, _ size: UInt32,
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ symbolWidth: Int32, _ symbolHeight: Int32,
  _ width: Int32, _ result: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  guard let context, let result else { return }
  let snapshot = Unmanaged<ButtonSnapshot>.fromOpaque(context).takeUnretainedValue()
  let titleBytes = UnsafeBufferPointer(start: bytes, count: count)
  let symbol = CGSize(width: CGFloat(symbolWidth) / 64, height: CGFloat(symbolHeight) / 64)
  guard
    let answer = snapshot.measure(
      ButtonFace(style: style, size: size), titleBytes: titleBytes, symbol: symbol, width: width)
  else { return }
  result.pointee.width = Float(answer.size.width)
  result.pointee.height = Float(answer.size.height)
  result.pointee.baseline = Float(answer.baseline)
}

private func measureSymbol(
  _ context: UnsafeMutableRawPointer?, _ bytes: UnsafePointer<UInt8>?,
  _ count: Int, _ result: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  guard let context, let result else { return }
  let snapshot = Unmanaged<ButtonSnapshot>.fromOpaque(context).takeUnretainedValue()
  guard let size = snapshot.symbolSize(UnsafeBufferPointer(start: bytes, count: count)) else {
    return
  }
  result.pointee.width = Float(size.width)
  result.pointee.height = Float(size.height)
}

#if DATE_METRICS
  private func measureDate(
    _ context: UnsafeMutableRawPointer?, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
    _ limits: ExactSceneFormControl, _ width: Int32,
    _ result: UnsafeMutablePointer<ExactSceneMetrics>?
  ) {
    guard let context, let result else { return }
    let snapshot = Unmanaged<ButtonSnapshot>.fromOpaque(context).takeUnretainedValue()
    let value = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    guard let answer = snapshot.calendar.measure(value, limits, width) else { return }
    result.pointee.width = Float(answer.size.width)
    result.pointee.height = Float(answer.size.height)
    result.pointee.baseline = Float(answer.baseline)
  }

  @MainActor func calendarForRevision(_ session: UnsafeMutableRawPointer)
    -> ButtonSnapshot.CalendarFace?
  {
    guard let context = calendarContext(session) else { return nil }
    return Unmanaged<ButtonSnapshot>.fromOpaque(context).takeUnretainedValue().calendar
  }
#endif

private func releaseButtons(_ context: UnsafeMutableRawPointer?) {
  if let context { Unmanaged<ButtonSnapshot>.fromOpaque(context).release() }
}

@MainActor
final class ButtonEnvironment {
  private struct Key: Equatable {
    let category: UIContentSizeCategory
    let scale: CGFloat
    let locale: ButtonLocale
    let weight: UILegibilityWeight
  }

  private static let token = NSObject()
  private static func key() -> UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
  }
  private var previous: Key?
  private var generation: UInt64 = 0
  private var observer: NSObjectProtocol?
  #if DATE_METRICS
    private var zoneObserver: NSObjectProtocol?
  #endif

  static func install(_ view: SessionView, _ raw: UnsafeMutableRawPointer, _ open: Bool) throws {
    let environment = ButtonEnvironment()
    guard environment.update(view, raw) == true else {
      let refusal = stringBytes { exact_session_error(raw, $0) }
      let fallback = "Could not capture native button measurements for this session"
      throw NSError(domain: refusal.isEmpty ? fallback : refusal, code: 1)
    }
    objc_setAssociatedObject(view, key(), environment, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    func watch(_ name: Notification.Name) -> NSObjectProtocol {
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) {
        [weak view] _ in
        MainActor.assumeIsolated {
          if let view { refresh(view) }
        }
      }
    }
    environment.observer = watch(NSLocale.currentLocaleDidChangeNotification)
    #if DATE_METRICS
      environment.zoneObserver = watch(.NSSystemTimeZoneDidChange)
    #endif
    if open {
      let root: StaticString = "/"
      guard exact_session_open(raw, root.utf8Start, root.utf8CodeUnitCount) else {
        throw NSError(domain: stringBytes { exact_session_error(raw, $0) }, code: 1)
      }
    }
  }

  deinit {
    #if DATE_METRICS
      if let zoneObserver { NotificationCenter.default.removeObserver(zoneObserver) }
    #endif
    if let observer { NotificationCenter.default.removeObserver(observer) }
  }

  static func refresh(_ view: SessionView) {
    guard let environment = objc_getAssociatedObject(view, key()) as? ButtonEnvironment,
      let session = view.session, let changed = environment.update(view, session)
    else { return }
    if changed {
      #if BUTTON_METRICS
        view.refreshMaterialAppearance()
      #endif
      view.take()
    } else {
      view.refuse("Could not update native button measurements")
    }
  }

  private func update(_ view: SessionView, _ raw: UnsafeMutableRawPointer) -> Bool? {
    var traits = view.traitCollection
    if traits.displayScale <= 0 {
      traits = UITraitCollection(traitsFrom: [
        traits, UITraitCollection(displayScale: UIScreen.main.scale),
      ])
    }
    let key = Key(
      category: traits.preferredContentSizeCategory, scale: traits.displayScale,
      locale: ButtonLocale(), weight: traits.legibilityWeight)
    guard key != previous else { return nil }
    var symbols: [String: UIImage] = [:]
    let font = UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits)
    let configuration = UIImage.SymbolConfiguration(font: font)
    for (role, key) in admittedButtonSymbols {
      guard let image = view.symbolImage(key) else { return false }
      symbols[role] = image.applyingSymbolConfiguration(configuration) ?? image
    }
    guard let snapshot = ButtonSnapshot(
      faces: admittedButtons, traits: traits, symbols: symbols, locale: key.locale, host: view)
    else { return false }
    let owned = Unmanaged.passRetained(snapshot).toOpaque()
    #if DATE_METRICS
      let published = publishButtonMetrics(
        raw, generation + 1, owned, measureButton, measureSymbol, measureDate, releaseButtons)
    #else
      let published = publishButtonMetrics(
        raw, generation + 1, owned, measureButton, measureSymbol, releaseButtons)
    #endif
    guard published else { return false }
    generation += 1
    previous = key
    return true
  }
}
