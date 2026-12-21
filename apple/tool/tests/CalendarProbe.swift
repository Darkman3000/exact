import UIKit

enum Table { case formcontrol }
struct ExactSceneFormControl {
  var flags: UInt32
  var min: Float
  var max: Float
}
struct NativeTarget {
  struct Target {
    let node: UInt32
    let generation: UInt32
  }
  let target: Target
}
final class Snapshot {
  var generation: UInt32 = 1
  var day = ""
  var blocked = false
  var limits: ExactSceneFormControl?
  var calendar: ButtonSnapshot.CalendarFace?
  func row(_ id: UInt32, _ table: Table) -> ExactSceneFormControl? { limits }
  func inert(_ id: UInt32) -> Bool { blocked }
  func text(_ id: UInt32) -> String { day }
  func name(_ id: UInt32) -> String { "Sample date" }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    NativeTarget(target: .init(node: id, generation: generation))
  }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { generation == self.generation }
}
enum SceneNativeEvent { case controlinput, controlchange }
final class SessionView {
  var snapshot: Snapshot?
  var views = [UInt32: UIView]()
  var events = [String]()
  func postNativeInput(_ target: NativeTarget, _ kind: SceneNativeEvent, value: String) -> Bool {
    events.append("\(kind) \(value)")
    return true
  }
  func runPosted(shown: Bool) { precondition(shown && events.count == 2) }
}

@main final class CalendarApp: UIResponder, UIApplicationDelegate {}

@objc(CalendarScene) final class CalendarScene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  let owner = UIViewController()
  let host = SessionView()
  let snapshot = Snapshot()
  let picker = SceneDatePicker()
  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    UIView.setAnimationsEnabled(false)
    let win = UIWindow(windowScene: scene)
    window = win
    win.rootViewController = owner
    owner.view.backgroundColor = .white
    win.makeKeyAndVisible()
    host.snapshot = snapshot
    picker.tag = 7
    host.views[7] = picker
    owner.view.addSubview(picker)
    picker.frame = CGRect(x: 24, y: 90, width: 192, height: 44)
    Task { await run() }
  }
  func wait(_ condition: () -> Bool) async {
    let deadline = Date().addingTimeInterval(10)
    while !condition() && Date() < deadline { try? await Task.sleep(nanoseconds: 50_000_000) }
    precondition(condition())
  }
  func open() async -> UICalendarSelectionSingleDate {
    await wait { self.owner.presentedViewController == nil }
    picker.sendActions(for: .primaryActionTriggered)
    await wait {
      self.owner.presentedViewController?.view.window != nil
        && self.owner.presentedViewController?.isBeingPresented == false
    }
    let top = owner.presentedViewController as! UINavigationController
    let calendar = top.topViewController!.view as! UICalendarView
    precondition(calendar.calendar.identifier == .gregorian && calendar.timeZone == .current)
    return calendar.selectionBehavior as! UICalendarSelectionSingleDate
  }
  func cancel() async {
    let panel = owner.presentedViewController as! UINavigationController
    let item = panel.topViewController!.navigationItem.rightBarButtonItem!
    UIApplication.shared.sendAction(item.action!, to: item.target, from: item, for: nil)
    await wait { self.owner.presentedViewController == nil }
  }
  func update(_ day: String) {
    snapshot.day = day
    picker.apply(host, 7)
  }
  private func finish(_ message: String) -> Never {
    print(message)
    fflush(stdout)
    exit(0)
  }

  func run() async {
    await wait { self.picker.window != nil }
    if CommandLine.arguments.contains("--first-fit") { await fitDates() }
    let cal = Calendar(identifier: .gregorian)
    let now = Date()
    let today = cal.dateComponents([.year, .month, .day], from: now)
    let label = PickerValue.display(now, isTime: false)!
    update("")
    precondition(picker.configuration?.title == nil && picker.accessibilityValue == nil)
    let first = await open()
    precondition(picker.accessibilityLabel == "Sample date" && picker.configuration?.image != nil)
    if first.selectedDate != nil {
      finish("Unexpected selected day")
    }
    await cancel()
    picker.dateSelection(first, didSelectDate: today)
    precondition(host.events.isEmpty)
    update("2024-02-29")
    precondition(picker.configuration?.image == nil && picker.configuration?.title != nil)
    precondition(picker.accessibilityValue == picker.configuration?.title)
    let prior = await open()
    precondition(prior.selectedDate?.day == 29)
    update("")
    await wait { self.owner.presentedViewController == nil }
    let detached = await open()
    precondition(detached.selectedDate == nil && picker.configuration?.title == nil)
    precondition(picker.accessibilityValue == nil && picker.configuration?.image != nil)
    picker.removeFromSuperview()
    await wait { self.owner.presentedViewController == nil }
    owner.view.addSubview(picker)
    picker.dateSelection(detached, didSelectDate: today)
    let second = await open()
    precondition(second.selectedDate == nil)
    picker.dateSelection(prior, didSelectDate: today)
    precondition(host.events.isEmpty)
    picker.dateSelection(second, didSelectDate: today)
    picker.dateSelection(second, didSelectDate: today)
    precondition(host.events == ["controlinput " + label, "controlchange " + label])
    host.events.removeAll()
    let stale = await open()
    snapshot.generation += 1
    picker.dateSelection(stale, didSelectDate: today)
    precondition(host.events.isEmpty)
    let blocked = await open()
    snapshot.blocked = true
    picker.dateSelection(blocked, didSelectDate: today)
    snapshot.blocked = false
    let disabled = await open()
    picker.isEnabled = false
    picker.dateSelection(disabled, didSelectDate: today)
    picker.isEnabled = true
    let replaced = await open()
    host.views.removeAll()
    picker.dateSelection(replaced, didSelectDate: today)
    host.views[7] = picker
    precondition(host.events.isEmpty)
    let earlier = await open()
    snapshot.limits = .init(flags: 24, min: 19723, max: 19723)
    update("")
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(earlier, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    let limited = await open()
    precondition(limited.selectedDate == nil)
    picker.dateSelection(limited, didSelectDate: DateComponents(year: 2024, month: 1, day: 2))
    precondition(host.events.isEmpty)
    let exact = await open()
    picker.dateSelection(exact, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    precondition(host.events == ["controlinput 2024-01-01", "controlchange 2024-01-01"])
    host.events.removeAll()
    await wait { self.owner.presentedViewController == nil }
    snapshot.limits = .init(flags: 24, min: -141437, max: -141428)
    update("1582-10-10")
    picker.sendActions(for: .primaryActionTriggered)
    precondition(owner.presentedViewController == nil && host.events.isEmpty)
    snapshot.limits = nil
    update("1582-10-10")
    let cutover = await open()
    precondition(cutover.selectedDate == nil)
    picker.dateSelection(cutover, didSelectDate: DateComponents(year: 1582, month: 10, day: 15))
    precondition(host.events == ["controlinput 1582-10-15", "controlchange 1582-10-15"])
    snapshot.limits = .init(flags: 8, min: 1_100_000, max: 0)
    update("9999-12-31")
    let far = await open()
    precondition(far.selectedDate?.year == 9999)
    await cancel()
    finish("Calendar checks passed")
  }
}

extension CalendarScene {
  static var captures = 0
  static func didCapture() {
    precondition(Thread.isMainThread)
    captures += 1
  }

  typealias Fit = (size: CGSize, baseline: CGFloat)

  func measure(_ face: ButtonSnapshot.CalendarFace, at width: CGFloat) async -> Fit {
    let day = snapshot.day
    let limits = snapshot.limits ?? .init(flags: 0, min: 0, max: 0)
    return await withCheckedContinuation { result in
      DispatchQueue.global().async {
        precondition(!Thread.isMainThread)
        result.resume(returning: face.measure(day, limits, Int32(width * 64))!)
      }
    }
  }

  func fitDates() async {
    let page = UIViewController()
    owner.addChild(page)
    owner.view.addSubview(page.view)
    page.didMove(toParent: owner)
    page.view.frame = owner.view.bounds
    page.view.addSubview(picker)

    let local = Calendar(identifier: .gregorian)
    let format = Date.FormatStyle(
      date: .abbreviated, time: .omitted, locale: .current, calendar: local,
      timeZone: local.timeZone)
    let may = local.date(from: DateComponents(year: 2027, month: 5, day: 5, hour: 12))!
    let leap = local.date(from: DateComponents(year: 2028, month: 2, day: 29, hour: 12))!
    let dates: [(String, ExactSceneFormControl?, Date?)] = [
      ("", nil, nil),
      ("2027-09-22", .init(flags: 16, min: 0, max: 20_943), may),
      ("2028-02-29", nil, leap),
    ]
    let scale = page.traitCollection.displayScale
    precondition(scale >= 1)
    var checked = 0
    var normalHeight: CGFloat?
    var worst: CGFloat = 0
    for weight in [UILegibilityWeight.regular, .bold] {
      for category in [UIContentSizeCategory.large, .accessibilityExtraLarge] {
        let large = category != .large
        if #available(iOS 17.0, *) {
          page.traitOverrides.preferredContentSizeCategory = category
          page.traitOverrides.legibilityWeight = weight
          page.view.updateTraitsIfNeeded()
        } else {
          let change = UITraitCollection(traitsFrom: [
            UITraitCollection(preferredContentSizeCategory: category),
            UITraitCollection(legibilityWeight: weight),
          ])
          owner.setOverrideTraitCollection(change, forChild: page)
        }
        let traits = page.view.traitCollection
        precondition(
          category == traits.preferredContentSizeCategory && weight == traits.legibilityWeight)
        for parent in [nil, page.view] {
          let count = Self.captures + 1
          let cold = ButtonSnapshot(faces: [:], traits: traits, host: parent)!.calendar
          snapshot.calendar = cold
          for (input, limits, expected) in dates {
            snapshot.day = input
            snapshot.limits = limits
            for offer: CGFloat in [300, 124.25, 69] {
              let first = await measure(cold, at: offer)
              let width = min(first.size.width, offer)
              picker.frame = CGRect(x: 24, y: 90, width: width, height: first.size.height)
              picker.apply(host, 7)
              picker.layoutIfNeeded()
              let title = expected?.formatted(format)
              precondition(picker.configuration?.title == title)
              let fit = picker.sizeThatFits(CGSize(width: offer, height: 4096))
              var baseline = fit.height
              if let title {
                let label = picker.titleLabel!
                precondition(label.text == title && label.window != nil)
                baseline = label.convert(CGPoint.zero, to: picker).y + label.font.ascender
              } else {
                precondition(picker.imageView?.image != nil)
              }
              let resized = max(
                abs(fit.height - picker.bounds.height), abs(min(offer, fit.width) - width))
              let error = max(resized, abs(baseline - first.baseline)) * scale
              if !(error <= 1.000001) {
                print("\(category) \(weight) \(input) at \(offer) pt, scale \(scale)")
                print("Worker \(first), mounted UIKit \(fit), baseline \(baseline)")
                finish("Date field would resize")
              }
              worst = max(worst, error)
              let warm = await measure(cold, at: offer)
              precondition(warm == first && Self.captures == count)
              checked += 1
              if offer == 300 && expected == leap {
                if large {
                  precondition(normalHeight! < fit.height)
                } else {
                  normalHeight = fit.height
                }
              }
            }
          }
        }
      }
    }
    print("\(Locale.current.identifier) \(checked) mounted fits, worst edge \(worst) px")
    precondition(checked == 72)
    finish("First dates fit in \(Locale.current.language.languageCode!.identifier)")
  }
}
