import CoreText
import UIKit

struct ButtonLocale: Equatable {
  let id = Locale.current.identifier
  #if DATE_METRICS
    let label = DateLabel()
  #endif
}

struct ButtonFace: Hashable {
  let style, size: UInt32
}

/// Byte-exact key storing up to 24 UTF-8 bytes inline to avoid heap `Data` copies on hot lookups.
struct ButtonByteKey: Hashable {
  private let w0, w1, w2: UInt64
  private let inlineCount: UInt8
  private let overflow: Data?

  init(_ bytes: UnsafeBufferPointer<UInt8>) {
    let n = bytes.count
    if n <= 24 {
      var words: (UInt64, UInt64, UInt64) = (0, 0, 0)
      if let base = bytes.baseAddress {
        withUnsafeMutableBytes(of: &words) { dst in
          dst.copyBytes(from: UnsafeRawBufferPointer(start: base, count: n))
        }
      }
      (w0, w1, w2, inlineCount, overflow) = (words.0, words.1, words.2, UInt8(n), nil)
    } else {
      (w0, w1, w2, inlineCount, overflow) = (0, 0, 0, 255, Data(bytes))
    }
  }

  init(_ string: String) {
    var copy = string
    self = copy.withUTF8 { Self($0) }
  }
}

/// No control, attributed UIKit string or trait collection travels with the snapshot.
final class ButtonSnapshot {
  private struct Caption {
    let horizontal, vertical, baseline: CGFloat
  }

  private struct Metrics {
    let minimum: CGSize
    let attributes: [NSAttributedString.Key: Any]
    let lineHeight: CGFloat
    var leading: CGFloat
    let captions: [ButtonByteKey: Caption]
    let images: [Dimensions: Symbol]
  }

  private struct Dimensions: Hashable {
    let width, height: Int
    init(_ size: CGSize) {
      width = Int((size.width * 64).rounded())
      height = Int((size.height * 64).rounded())
    }
  }

  private struct Symbol {
    let alone: CGSize
    let captions: [ButtonByteKey: Caption]
  }

  private let symbols: [ButtonByteKey: CGSize]
  #if DATE_METRICS
    let calendar: CalendarFace
  #endif
  private let scale: CGFloat
  private let faces: [ButtonFace: Metrics]

  @MainActor
  init?(
    faces requested: [ButtonFace: [String]], traits: UITraitCollection,
    symbols: [String: UIImage] = [:], locale: ButtonLocale = ButtonLocale(), host: UIView? = nil
  ) {
    var byBytes: [ButtonByteKey: CGSize] = [:]
    byBytes.reserveCapacity(symbols.count)
    for (role, image) in symbols { byBytes[ButtonByteKey(role)] = image.size }
    self.symbols = byBytes
    let scale = traits.displayScale
    guard scale > 0 else { return nil }
    var captured: [ButtonFace: Metrics] = [:]
    captured.reserveCapacity(requested.count)
    traits.performAsCurrent {
      for (face, titles) in requested {
        captured[face] = Self.capture(
          face, traits: traits, scale: scale, titles: titles, symbols: symbols)
      }
    }
    guard captured.count == requested.count else { return nil }
    self.scale = scale
    faces = captured
    #if DATE_METRICS
      guard let calendar = CalendarFace(traits, locale.label, host) else { return nil }
      self.calendar = calendar
    #endif
  }

  func symbolSize(_ roleBytes: UnsafeBufferPointer<UInt8>) -> CGSize? {
    symbols[ButtonByteKey(roleBytes)]
  }

  @MainActor
  private static func capture(
    _ face: ButtonFace, traits: UITraitCollection, scale: CGFloat, titles: [String],
    symbols: [String: UIImage]
  )
    -> Metrics?
  {
    #if BUTTON_METRICS
      let glass = (9...12).contains(face.style)
      guard face.size <= 3, glass || [1, 6, 8].contains(face.style) else { return nil }
      if #unavailable(iOS 26.0), glass, face.size != 0 { return nil }
      let config = buttonConfiguration(style: face.style, size: face.size, traits: traits)
      return sample(probe(traits, scale), config, scale, titles, symbols: symbols, mixed: true)
    #else
      return nil
    #endif
  }

  @MainActor private static func probe(_ traits: UITraitCollection, _ scale: CGFloat) -> UIButton {
    let button = UIButton(type: .system)
    if #available(iOS 17.0, *) {
      button.traitOverrides.preferredContentSizeCategory = traits.preferredContentSizeCategory
      button.traitOverrides.legibilityWeight = traits.legibilityWeight
      button.traitOverrides.displayScale = scale
    }
    return button
  }

  @MainActor private static func sample(
    _ button: UIButton, _ face: UIButton.Configuration, _ scale: CGFloat, _ titles: [String],
    symbols: [String: UIImage], mixed: Bool
  ) -> Metrics? {
    var configuration = face
    let offer = CGSize(width: 4096, height: 4096)
    func fit() -> CGSize {
      button.configuration = configuration
      let size = button.sizeThatFits(offer)
      button.bounds = CGRect(origin: .zero, size: size)
      button.setNeedsLayout()
      button.layoutIfNeeded()
      return size
    }

    let minimum = fit()
    configuration.title = "M"
    guard fit().height > 0, let label = button.titleLabel, let font = label.font else { return nil }
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineBreakStrategy = label.lineBreakStrategy
    let lineHeight = CTFontGetAscent(font) + CTFontGetDescent(font)
    guard lineHeight.isFinite, lineHeight > 0 else { return nil }

    // Even identical fonts and line metrics can have different vertical
    // allowances (e.g. pointed and unpointed text). Capture the actual
    // product's caption parts. Layout joins text nodes with a space.
    // Key by bytes: canonical equivalents need not have the same insets.
    func captureTitles() -> [ButtonByteKey: Caption]? {
      var captions: [ButtonByteKey: Caption] = [:]
      captions.reserveCapacity(titles.count)
      for title in titles {
        let key = ButtonByteKey(title)
        if captions[key] != nil { continue }
        configuration.title = title
        let size = fit()
        guard let label = button.titleLabel, label.bounds.height > 0 else { return nil }
        let first = label.convert(CGPoint.zero, to: button).y + font.ascender
        guard size.height.isFinite, first.isFinite, first > 0 else { return nil }
        // Both bounds are pixel-aligned. Keep their difference on the same
        // grid so a later width offer cannot round a floating-point residue up.
        captions[key] = Caption(
          horizontal: ((size.width - label.bounds.width) * scale).rounded() / scale,
          vertical: size.height - label.bounds.height, baseline: first)
      }
      return captions
    }
    guard let captions = captureTitles() else { return nil }
    var images: [Dimensions: Symbol] = [:]
    if !symbols.isEmpty {
      let symbolConfig = UIImage.SymbolConfiguration(font: font)
      for image in symbols.values {
        let dimensions = Dimensions(image.size)
        if images[dimensions] != nil { continue }
        configuration.image = image
        if mixed { configuration.preferredSymbolConfigurationForImage = symbolConfig }
        configuration.title = nil
        let alone = fit()
        guard let captions = mixed ? captureTitles() : [:] else { return nil }
        images[dimensions] = Symbol(alone: alone, captions: captions)
      }
    }
    let copiedParagraph = paragraph.copy() as! NSParagraphStyle
    return Metrics(
      minimum: minimum,
      attributes: [.font: font, .paragraphStyle: copiedParagraph],
      lineHeight: lineHeight, leading: CTFontGetLeading(font),
      captions: captions, images: images)
  }

  private static func minimumWidth(_ string: NSAttributedString) -> CGFloat? {
    guard
      let tokens = CFStringTokenizerCreate(
        nil, string.string as CFString, CFRange(location: 0, length: string.length),
        kCFStringTokenizerUnitLineBreak, nil)
    else { return nil }
    let setter = CTTypesetterCreateWithAttributedString(string)
    var widest: CGFloat = 0
    while !CFStringTokenizerAdvanceToNextToken(tokens).isEmpty {
      let line = CTTypesetterCreateLine(setter, CFStringTokenizerGetCurrentTokenRange(tokens))
      let advance =
        CTLineGetTypographicBounds(line, nil, nil, nil)
        - CTLineGetTrailingWhitespaceWidth(line)
      widest = max(widest, CGFloat(advance))
    }
    return widest
  }

  /// Widths cross in 1/64 pt. A negative offer means max-content and zero means min-content.
  func measure(_ face: ButtonFace, title: String, symbol: CGSize, width: Int32)
    -> (size: CGSize, baseline: CGFloat)?
  {
    var copy = title
    return copy.withUTF8 {
      measure(face, titleBytes: $0, symbol: symbol, width: width, providedTitle: title)
    }
  }

  func measure(
    _ face: ButtonFace, titleBytes: UnsafeBufferPointer<UInt8>, symbol: CGSize, width: Int32,
    providedTitle: String? = nil
  ) -> (size: CGSize, baseline: CGFloat)? {
    guard let metrics = faces[face] else { return nil }
    return Self.measure(metrics, scale, titleBytes, symbol, width, providedTitle)
  }

  private static func measure(
    _ metrics: Metrics, _ scale: CGFloat, _ titleBytes: UnsafeBufferPointer<UInt8>,
    _ symbol: CGSize, _ width: Int32, _ providedTitle: String?
  ) -> (size: CGSize, baseline: CGFloat)? {
    func snap(_ value: CGFloat) -> CGFloat { ceil(value * scale) / scale }
    let hasImage = symbol.width > 0 && symbol.height > 0
    let image = metrics.images[Dimensions(symbol)]
    if hasImage && image == nil { return nil }
    if titleBytes.isEmpty {
      let size = image?.alone ?? metrics.minimum
      return (size, size.height)
    }
    let captions = image?.captions ?? metrics.captions
    var extra: CGFloat = 0
    var vertical: CGFloat = 0
    var baseline: CGFloat = 0
    let count = titleBytes.count
    if let base = titleBytes.baseAddress {
      var i = 0
      while i < count {
        while i < count && base[i] == 0x20 { i += 1 }
        if i >= count { break }
        let start = i
        while i < count && base[i] != 0x20 { i += 1 }
        let slice = UnsafeBufferPointer(start: base.advanced(by: start), count: i - start)
        guard let caption = captions[ButtonByteKey(slice)] else { return nil }
        extra = max(extra, caption.horizontal)
        vertical = max(vertical, caption.vertical)
        baseline = max(baseline, caption.baseline)
      }
    }
    let title = providedTitle ?? String(decoding: titleBytes, as: UTF8.self)
    let string = NSAttributedString(string: title, attributes: metrics.attributes)
    let widest: CGFloat
    let block: CGFloat
    if width == 0 {
      guard let minimum = Self.minimumWidth(string) else { return nil }
      widest = minimum
      block = metrics.lineHeight
    } else {
      // The paragraph engine accounts for trailing whitespace in visual
      // order and applies last-line push-out before measuring the widest line.
      let contentWidth = CGFloat(width) / 64 - extra
      // UIKit fits the label to a whole number of pixels. When its chrome
      // consumes the offer, it measures the natural title.
      let limit = contentWidth > 0 ? snap(contentWidth) : CGFloat.greatestFiniteMagnitude
      let bounds = string.boundingRect(
        with: CGSize(width: limit, height: .greatestFiniteMagnitude),
        options: [.usesLineFragmentOrigin, .usesFontLeading], context: nil)
      widest = bounds.width
      // UILabel keeps leading between lines and omits it below the last.
      block = max(metrics.lineHeight, bounds.height - metrics.leading)
    }
    let height = max(metrics.minimum.height, snap(block) + vertical)
    let size = CGSize(width: max(metrics.minimum.width, snap(widest) + extra), height: height)
    return (size, max(0, min(size.height, baseline)))
  }
}

#if DATE_METRICS
  extension ButtonSnapshot {
    final class CalendarFace {
      let label: DateLabel
      private let category: UIContentSizeCategory
      private let weight: UILegibilityWeight
      private let scale: CGFloat
      private let sampleTitle: String
      private let metrics: Metrics
      private let symbol: CGSize

      @MainActor init?(_ traits: UITraitCollection, _ label: DateLabel, _ host: UIView?) {
        category = traits.preferredContentSizeCategory
        weight = traits.legibilityWeight
        scale = traits.displayScale
        self.label = label

        // Only the button's insets and first line come from the sample.
        // Core Text measures the full formatted title at each offered width.
        guard let seed = label.read("2026-01-19", nil).1 else { return nil }
        sampleTitle = seed
        let words = seed.utf8.split(separator: 0x20).map { String(decoding: $0, as: UTF8.self) }
        var captured: Metrics?
        var iconSize = CGSize.zero
        traits.performAsCurrent {
          guard let icon = UIImage(systemName: "calendar") else { return }
          let button = ButtonSnapshot.probe(traits, traits.displayScale)
          // UIKit resolves the bold calendar symbol's width in a window.
          // At cold start the session may not have joined its window yet.
          let parent: UIView
          var staging: UIWindow?
          if let host, host.window != nil {
            parent = host
          } else {
            let window = UIWindow(frame: .zero)
            staging = window
            window.isHidden = true
            window.isUserInteractionEnabled = false
            window.accessibilityElementsHidden = true
            if #available(iOS 17.0, *) {
              parent = window
            } else {
              let root = UIViewController(), child = UIViewController()
              root.addChild(child)
              root.view.addSubview(child.view)
              child.didMove(toParent: root)
              root.setOverrideTraitCollection(traits, forChild: child)
              window.rootViewController = root
              parent = child.view
            }
          }
          button.isHidden = true
          button.accessibilityElementsHidden = true
          parent.addSubview(button)
          if #available(iOS 17.0, *) { button.updateTraitsIfNeeded() }
          defer { withExtendedLifetime((parent, staging)) { button.removeFromSuperview() } }
          iconSize = icon.size
          captured = ButtonSnapshot.sample(
            button, .gray(), traits.displayScale, words, symbols: ["calendar": icon],
            mixed: false)
        }
        guard var captured else { return nil }
        captured.leading = max(0, captured.leading)
        metrics = captured
        symbol = iconSize
      }

      @MainActor func apply(to control: UIButton) {
        if #available(iOS 17.0, *) {
          control.traitOverrides.preferredContentSizeCategory = category
          control.traitOverrides.legibilityWeight = weight
          control.traitOverrides.displayScale = scale
        }
      }

      func measure(_ value: String, _ bounds: ExactSceneFormControl, _ width: Int32)
        -> (size: CGSize, baseline: CGFloat)?
      {
        let title = label.read(value, bounds).1
        var key = title == nil ? "" : sampleTitle
        return key.withUTF8 {
          ButtonSnapshot.measure(
            metrics, scale, $0, title == nil ? symbol : .zero, width, title)
        }
      }
    }
  }
#endif
