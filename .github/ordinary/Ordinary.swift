import UIKit

@main final class App: UIResponder, UIApplicationDelegate {
  func application(
    _ application: UIApplication,
    configurationForConnecting session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let config = UISceneConfiguration(name: nil, sessionRole: session.role)
    config.delegateClass = Scene.self
    return config
  }
}

final class Scene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    let w = UIWindow(windowScene: scene as! UIWindowScene)
    let page = UserDefaults.standard.string(forKey: "screen") ?? "pages"
    switch page {
    case "note": w.rootViewController = Composer()
    case "pages", "edge":
      let track = Track()
      track.nested = page == "edge"
      w.rootViewController = track
    default: preconditionFailure(page)
    }
    window = w
    w.makeKeyAndVisible()
  }
}

// Record the scroll view's decisions. Leave its offset and its target alone.
@MainActor func event(_ step: String, _ fields: [String: Any]) {
  var row = fields
  row["step"] = step
  row["uptime"] = ProcessInfo.processInfo.systemUptime
  row["pid"] = ProcessInfo.processInfo.processIdentifier
  var data = try! JSONSerialization.data(withJSONObject: row, options: .sortedKeys)
  data.append(10)
  let file = URL.documentsDirectory.appending(path: "events.jsonl")
  if FileManager.default.fileExists(atPath: file.path) {
    let handle = try! FileHandle(forWritingTo: file)
    try! handle.seekToEnd()
    try! handle.write(contentsOf: data)
    try! handle.close()
  } else {
    try! data.write(to: file)
  }
}

private func rect(_ r: CGRect) -> [CGFloat] { [r.minX, r.minY, r.width, r.height] }

final class Track: UIViewController, UIScrollViewDelegate {
  let reportDecisions = UserDefaults.standard.bool(forKey: "decisions")
  var nested = false
  let pager = UIScrollView()
  let width: CGFloat = 402
  let read = UIButton(configuration: .plain())

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    read.configuration?.title = "Read 0: 1"
    view.addSubview(read)
    let height: CGFloat = nested ? 700 : 500
    view.addSubview(pager)
    pager.isPagingEnabled = true
    pager.decelerationRate = .fast
    if reportDecisions { pager.delegate = self }
    pager.accessibilityIdentifier = "track"
    pager.contentInsetAdjustmentBehavior = .never
    pager.bounds.size = CGSize(width: width, height: height)
    pager.contentSize = CGSize(width: 3 * width, height: height)
    for i in 0..<3 {
      let page: UIView
      if nested {
        let list = UIScrollView()
        list.accessibilityIdentifier = "day-\(i)"
        if reportDecisions { list.delegate = self }
        page = list
      } else {
        page = UIView()
      }
      page.frame = CGRect(x: CGFloat(i) * width, y: 0, width: width, height: height)
      page.backgroundColor = i == 1
        ? UIColor(red: 1, green: 165 / 255, blue: 0, alpha: 1)
        : UIColor(red: 0, green: 0, blue: 1, alpha: 1)
      pager.addSubview(page)
      let font = UIFont.systemFont(ofSize: 16)
      let labels = ["Page \(i)"] + (nested ? (0..<50).map { "Line \($0)" } : [])
      let step = ceil(font.lineHeight)
      for (row, text) in labels.enumerated() {
        let title = UILabel(frame: CGRect(x: 0, y: CGFloat(row) * step, width: width, height: step))
        title.font = font
        title.text = text
        page.addSubview(title)
      }
      (page as? UIScrollView)?.contentSize = CGSize(width: width, height: step * CGFloat(labels.count))
    }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let h = read.sizeThatFits(view.bounds.size).height
    let y: CGFloat
    if let top = UserDefaults.standard.string(forKey: "trackTop") {
      y = CGFloat(Double(top)!)
    } else {
      y = nested ? view.bounds.maxY - 700 : 80 + h
    }
    read.frame = CGRect(x: 0, y: y - h, width: width, height: h)
    pager.frame.origin = CGPoint(x: 0, y: y)
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    note("shown", pager)
  }

  private func note(_ step: String, _ s: UIScrollView, _ fields: [String: Any] = [:]) {
    var row = fields
    row["screen"] = rect(view.bounds)
    row["scale"] = view.window!.screen.scale
    row["name"] = s.accessibilityIdentifier!
    row["frame"] = rect(s.convert(s.bounds, to: view))
    row["content"] = [s.contentSize.width, s.contentSize.height]
    row["offset"] = [s.contentOffset.x, s.contentOffset.y]
    let i = s.adjustedContentInset
    row["insets"] = [i.top, i.left, i.bottom, i.right]
    row["paging"] = s.isPagingEnabled
    row["rate"] = s.decelerationRate.rawValue
    event(step, row)
  }

  func scrollViewWillBeginDragging(_ scrollView: UIScrollView) { note("down", scrollView) }

  func scrollViewWillEndDragging(
    _ scrollView: UIScrollView, withVelocity velocity: CGPoint, targetContentOffset target: UnsafeMutablePointer<CGPoint>
  ) {
    note("letGo", scrollView, ["velocity": [velocity.x, velocity.y],
                               "target": [target.pointee.x, target.pointee.y]])
  }

  func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate coast: Bool) {
    note(coast ? "coasting" : "settled", scrollView)
  }

  func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { note("settled", scrollView) }
}

final class Composer: UIViewController, UITextViewDelegate {
  let note = UITextView(frame: .zero)
  let item = UILabel()
  let draft = UILabel()

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    let title = UILabel()
    title.text = "New note"
    note.accessibilityLabel = "Note"
    note.accessibilityIdentifier = "note"
    note.delegate = self
    note.font = UIFont.preferredFont(forTextStyle: .body)
    let add = UIButton(configuration: .plain())
    add.configuration?.title = "Add"
    add.accessibilityIdentifier = "add"
    add.showsMenuAsPrimaryAction = true
    add.menu = UIMenu(children: ["Photo", "Dictation"].map { caption in
      UIAction(title: caption) { [weak self] _ in
        self?.item.text = caption
        self?.record(caption)
      }
    })
    item.text = "No attachment"
    item.accessibilityIdentifier = "kind"
    draft.text = "Draft · "
    draft.accessibilityIdentifier = "draft"
    let stack = UIStackView(arrangedSubviews: [title, note, add, item, draft])
    stack.axis = .vertical
    stack.alignment = .leading
    stack.spacing = 8
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    NSLayoutConstraint.activate([
      stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
      stack.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 16),
      stack.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
      note.widthAnchor.constraint(equalTo: stack.widthAnchor),
      note.heightAnchor.constraint(equalToConstant: 112),
    ])
  }

  func textViewDidChange(_ textView: UITextView) {
    draft.text = "Draft · " + textView.text
    record("typed")
  }
  func textViewDidBeginEditing(_ textView: UITextView) { record("focused") }
  func textViewDidEndEditing(_ textView: UITextView) { record("blurred") }

  private func record(_ step: String) {
    event(step, ["text": note.text ?? "", "focus": note.isFirstResponder,
                 "selection": [note.selectedRange.location, note.selectedRange.length]])
  }
}
