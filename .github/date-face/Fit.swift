import UIKit

private func phase(_ message: String) {
  let line = Data((message + "\n").utf8)
  FileHandle.standardError.write(line)
  try! line.write(to: URL.documentsDirectory.appending(path: "phase.txt"), options: .atomic)
}

private func check(
  _ ok: Bool, _ why: String = "", function: String = #function, at line: UInt = #line
) {
  if !ok {
    phase("The probe stopped at \(function), line \(line). \(why)")
    exit(1)
  }
}

private struct Sample {
  let button: ButtonSnapshot?
  let symbol: CGSize
  let log: CaptureLog
}

private let sizes: [UIContentSizeCategory] = [
  .large, .accessibilityExtraLarge, .accessibilityExtraExtraExtraLarge,
]

@MainActor private struct WindowCheck {
  let key = KeyWindows()
  let field = Capture.field
  let notices = Capture.notices

  func effects() -> [String: Int] {
    [
      "existingKeyWindows": key.ids.count,
      "changedKeys": key.ids == KeyWindows().ids ? 0 : 1,
      "windowEvents": Capture.notices - notices,
      "checkingFocus": field != nil ? 1 : 0,
      "lostFocus": field?.isFirstResponder == false ? 1 : 0,
      "sampleParentStillAlive": Capture.lastParent != nil ? 1 : 0,
    ]
  }

  @MainActor struct KeyWindows {
    let ids = Set(
      UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        .flatMap(\.windows).filter(\.isKeyWindow).map(ObjectIdentifier.init))
  }
}

@MainActor enum Capture {
  enum Place: String, CaseIterable { case detached, resolved, parent, hidden, mounted }
  static var place = Place.detached
  static weak var screen: UIView?
  static weak var field: UITextField?
  static weak var lastParent: UIView?
  static var sampled: Detached?
  static var notices = 0

  static func stage(_ view: UIButton) -> () -> Void {
    let root: UIView?
    switch place {
    case .detached, .resolved: root = nil
    case .parent: root = UIView()
    case .hidden:
      let window = screen?.window?.windowScene.map { UIWindow(windowScene: $0) }
        ?? UIWindow(frame: .zero)
      window.isHidden = true
      window.isUserInteractionEnabled = false
      root = window
    case .mounted: root = screen!
    }
    lastParent = place == .mounted ? nil : root
    if let parent = lastParent {
      parent.isHidden = true
      parent.accessibilityElementsHidden = true
      parent.traitOverrides.preferredContentSizeCategory = view.traitOverrides.preferredContentSizeCategory
      parent.traitOverrides.legibilityWeight = view.traitOverrides.legibilityWeight
    }
    if let root {
      view.isHidden = true
      view.accessibilityElementsHidden = true
      root.addSubview(view)
    }
    view.updateTraitsIfNeeded()
    return { withExtendedLifetime(root) { view.removeFromSuperview() } }
  }

  fileprivate static func take(_ titles: [String?], _ traits: UITraitCollection) -> Sample {
    let keys = Set(titles.compactMap { $0 }.flatMap { $0.utf8.split(separator: 0x20).map { Data($0) } })
    let words = keys.map { String(decoding: $0, as: UTF8.self) }.sorted()
    let before = WindowCheck()
    var symbol: CGSize = .zero
    var snapshot: ButtonSnapshot?
    @MainActor func read() {
      let icon = place == .resolved
        ? UIImage(systemName: "calendar", compatibleWith: traits)!
        : UIImage(systemName: "calendar")!
      symbol = icon.size
      snapshot = ButtonSnapshot(
        faces: [ButtonFace(style: 2, size: 0): words], traits: traits, symbols: ["calendar": icon])
    }
    sampled = nil
    lastParent = nil
    fits = 0
    let start = CACurrentMediaTime()
    autoreleasepool {
      if place == .resolved { traits.performAsCurrent { read() } }
      else { read() }
    }
    let log = CaptureLog(
      sampled: sampled, words: words.count, fits: fits,
      elapsedMs: (CACurrentMediaTime() - start) * 1_000,
      available: snapshot != nil, effects: before.effects())
    return Sample(button: snapshot, symbol: symbol, log: log)
  }

  static func record(_ button: UIButton, _ font: UIFont) {
    let actual = button.traitCollection
    sampled = Detached(
      mounted: button.window != nil, actualCategory: actual.preferredContentSizeCategory.rawValue,
      actualWeight: actual.legibilityWeight.rawValue, pointSize: font.pointSize, font: font.fontName)
  }

  static var fits = 0
  static func fit() {
    check(Thread.isMainThread)
    fits += 1
  }
}

@MainActor private func describe(_ control: UIButton, _ size: CGSize) -> Anatomy {
  control.bounds = CGRect(origin: .zero, size: size)
  control.setNeedsLayout()
  control.layoutIfNeeded()
  var result = Anatomy(size: box(size))
  if let view = control.imageView, view.image != nil {
    result.image = frame(view.convert(view.bounds, to: control))
  }
  if let label = control.titleLabel, let font = label.font,
    control.configuration?.title != nil
  {
    let rect = label.convert(label.bounds, to: control)
    result.label = frame(rect)
    result.needed = box(label.sizeThatFits(CGSize(width: rect.width, height: 4096)))
    result.baseline = rect.minY + font.ascender
    result.font = [
      "points": font.pointSize, "ascent": font.ascender, "descent": font.descender,
      "line": font.lineHeight, "leading": font.leading, "cap": font.capHeight,
    ]
    result.name = font.fontName
    result.layout = [
      label.numberOfLines, Int(label.lineBreakStrategy.rawValue), label.lineBreakMode.rawValue,
    ]
  }
  return result
}

@concurrent private func predictions(
  _ snapshot: sending ButtonSnapshot?, _ face: ButtonFace, _ titles: [String?],
  _ keys: [String?], _ symbol: CGSize
) async -> [[CGFloat]?] {
  phase("Measuring the captured dates on the worker")
  check(!Thread.isMainThread)
  return readSample(snapshot, face, titles, keys, symbol)
}

private func readSample(
  _ snapshot: ButtonSnapshot?, _ face: ButtonFace, _ titles: [String?],
  _ keys: [String?], _ symbol: CGSize
) -> [[CGFloat]?] {
  func read() -> [[CGFloat]?] {
    zip(titles, keys).flatMap { title, proxy in
      offers.map { width -> [CGFloat]? in
        guard let snapshot, (title == nil) == (proxy == nil) else { return nil }
        var key = proxy ?? ""
        let result = key.withUTF8 {
          snapshot.measure(
            face, titleBytes: $0, symbol: title == nil ? symbol : .zero,
            width: Int32(width * 64), providedTitle: title)
        }
        return result.map { box($0.size) + [$0.baseline] }
      }
    }
  }
  let cold = read()
  check(cold == read(), "Warm results differ.")
  return cold
}

@MainActor private final class Launch: NSObject {
  static let samples = Launch()
  private let january: String
  private var cold: [String: Sample] = [:]

  private override init() {
    let value = PickerValue(isTime: false, text: "2026-01-19", bounds: nil)
    january = value.chosen.formatted(
      Date.FormatStyle(
        date: .abbreviated, time: .omitted, locale: .current,
        calendar: value.calendar, timeZone: value.calendar.timeZone))
    super.init()
    for name in [
      UIWindow.didBecomeKeyNotification, UIWindow.didResignKeyNotification,
      UIWindow.didBecomeVisibleNotification, UIWindow.didBecomeHiddenNotification,
      UITextField.textDidEndEditingNotification, UIApplication.willResignActiveNotification,
    ] {
      NotificationCenter.default.addObserver(self, selector: #selector(record(_:)), name: name, object: nil)
    }
  }

  @objc private func record(_ notification: Notification) { Capture.notices += 1 }

  private func key(_ category: UIContentSizeCategory, _ bold: Bool) -> String {
    "\(category.rawValue)-\(bold)-\(Capture.place.rawValue)"
  }

  func prepare(_ host: UIView) {
    check(host.window == nil && WindowCheck().key.ids.isEmpty && cold.isEmpty)
    for category in sizes {
      for bold in [false, true] {
        let traits = UITraitCollection(traitsFrom: [
          host.traitCollection, UITraitCollection(displayScale: UIScreen.main.scale),
          UITraitCollection(preferredContentSizeCategory: category),
          UITraitCollection(legibilityWeight: bold ? .bold : .regular),
        ])
        for place in Capture.Place.allCases where place != .mounted {
          Capture.place = place
          cold[key(category, bold)] = Capture.take([january], traits)
        }
      }
    }
  }

  func first(_ category: UIContentSizeCategory, _ bold: Bool, _ expected: String?) -> Sample {
    check(january == expected)
    return cold.removeValue(forKey: key(category, bold))!
  }
}

extension Delegate {
  func beforeFirstWindow() {
    check(window == nil && picker.window == nil)
    Launch.samples.prepare(picker)
  }
}

extension Delegate {
  private func setDate(_ iso: String) -> String? {
    scene.generation += 1
    scene.day = iso
    picker.apply(host, 7)
    return picker.configuration?.title
  }

  private func series(_ category: UIContentSizeCategory, _ bold: Bool) async -> Run {
    let weight: UILegibilityWeight = bold ? .bold : .regular
    @MainActor func set(_ view: UIView) {
      view.traitOverrides.preferredContentSizeCategory = category
      view.traitOverrides.legibilityWeight = weight
    }
    phase("\(category.rawValue) with bold \(bold)")
    set(picker)
    owner.view.layoutIfNeeded()
    await Task.yield()
    let traits = picker.traitCollection
    check(traits.preferredContentSizeCategory == category && traits.legibilityWeight == weight,
      "Resolved \(traits.preferredContentSizeCategory.rawValue), weight \(traits.legibilityWeight.rawValue)")
    let icon = UIImage(systemName: "calendar")!
    phase("Reading the titles from the picker")
    let titles = corpus.map { setDate($0.iso) }
    var samples: [Int: String] = [:]
    for (item, title) in zip(corpus, titles) where item.kind == "seed" && item.iso.hasSuffix("-19") {
      samples[Int(item.iso.dropFirst(5).prefix(2))!] = title
    }
    let month: [String?] = corpus.map { item in
      let day = PickerValue(isTime: false, text: item.iso, bounds: nil)
      return day.valid ? samples[day.calendar.component(.month, from: day.chosen)] : nil
    }
    let january = month.map { $0 == nil ? nil : samples[1] }
    let face = ButtonFace(style: 2, size: 0)
    Capture.screen = owner.view
    var logs: [String: CaptureLog] = [:]
    var alternate: [String: [[CGFloat]?]] = [:]

    @MainActor func test(_ name: String, _ keys: [String?]) async -> [[CGFloat]?] {
      let sample = Capture.take(keys, traits)
      logs[name] = sample.log
      let fits = Capture.fits
      let values = await predictions(sample.button, face, titles, keys, sample.symbol)
      check(Capture.fits == fits)
      return values
    }
    for place in Capture.Place.allCases {
      Capture.place = place
      if place != .mounted {
        let sample = Launch.samples.first(category, bold, samples[1])
        let key = "cold-" + place.rawValue
        logs[key] = sample.log
        let fits = Capture.fits
        alternate[key] = readSample(sample.button, face, titles, january, sample.symbol)
        check(Capture.fits == fits)
      }
      let key = "open-" + place.rawValue
      alternate[key] = await test(key, january)
      check(window?.isKeyWindow == true && Capture.field?.isFirstResponder == true)
    }
    Capture.place = .mounted
    let proposed = await test("known", titles)
    let sameMonth = await test("month", month)
    let one = await test("january", january)

    let control = UIButton(type: .system)
    set(control)
    owner.view.addSubview(control)
    defer { control.removeFromSuperview() }
    phase("Comparing the two mounted controls")
    var rows: [Row] = []
    for (item, expected) in zip(corpus, titles) {
      let title = setDate(item.iso)
      check(title == expected)
      var config = UIButton.Configuration.gray()
      config.title = title
      config.image = title == nil ? icon : nil
      control.configuration = config
      for width in offers {
        let estimate = proposed[rows.count]
        let offer = CGSize(width: width, height: 4096)
        let reference = describe(control, control.sizeThatFits(offer))
        let fit = picker.sizeThatFits(offer)
        let original = describe(picker, CGSize(width: width, height: 36))
        let candidate = estimate.map { describe(picker, CGSize(width: $0[0], height: $0[1])) }
        rows.append(Row(
          kind: item.kind, iso: item.iso, title: title, accessible: picker.accessibilityValue, width: width, reference: reference,
          pickerFit: box(fit), original: original,
          referenceAtWidth: describe(control, CGSize(width: width, height: reference.size[1])),
          proposedAtWidth: estimate.map { describe(picker, CGSize(width: width, height: $0[1])) },
          proposed: candidate, prediction: estimate, month: sameMonth[rows.count],
          january: one[rows.count]))
      }
    }
    return Run(
      category: category.rawValue, rtl: traits.layoutDirection == .rightToLeft,
      scale: traits.displayScale, bold: bold, captures: logs, months: samples.keys.sorted(), rows: rows, alternatives: alternate)
  }

  func measureDates() async -> Never {
    phase("Starting in \(Locale.current.identifier)")
    var runs: [String] = []
    let field = UITextField(frame: CGRect(x: 24, y: 180, width: 140, height: 44))
    owner.view.addSubview(field)
    Capture.field = field
    await wait { self.window?.isKeyWindow == true && field.becomeFirstResponder() }
    for category in sizes {
      for bold in [false, true] {
        let run = await series(category, bold)
        let name = "sample-\(runs.count).json"
        let file = URL.documentsDirectory.appending(path: name)
        phase("Saving \(name)")
        try! JSONEncoder().encode(run).write(to: file, options: .withoutOverwriting)
        runs.append(name)
      }
    }
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = .gmt
    let jan = calendar.date(from: DateComponents(year: 2026, month: 1, day: 9))!
    let january = jan.formatted(
      Date.FormatStyle(
        date: .abbreviated, time: .omitted, locale: .current, calendar: calendar, timeZone: .gmt))
    check(TimeZone.current.secondsFromGMT(for: jan) == 0)
    check(setDate("2026-01-09") == january)
    let record = Visit(
      locale: Locale.current.identifier, language: Locale.current.language.languageCode!.identifier,
      languages: Locale.preferredLanguages, zone: TimeZone.current.identifier,
      january: january,
      system: UIDevice.current.systemVersion, screen: box(UIScreen.main.bounds.size),
      offers: offers, runs: runs)
    let url = URL.documentsDirectory.appending(path: "fits.json")
    try! JSONEncoder().encode(record).write(to: url, options: .atomic)
    print("Finished date measurements in \(record.locale) · \(runs.count) environments")
    fflush(stdout)
    exit(0)
  }
}
