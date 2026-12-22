import UIKit

@main
final class App: UIResponder, UIApplicationDelegate {}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
    guard let scene = scene as? UIWindowScene else { return }
    let window = UIWindow(windowScene: scene)
    let menu = Menu()
    let nav = UINavigationController(rootViewController: menu)
    nav.delegate = menu
    nav.setNavigationBarHidden(true, animated: false)
    window.rootViewController = nav
    window.makeKeyAndVisible()
    self.window = window
  }
}

// Round text up to a display pixel as in the reported layout.
@MainActor
private func lineHeight(_ font: UIFont, in view: UIView) -> CGFloat {
  let scale = max(1, view.traitCollection.displayScale)
  return ceil(font.lineHeight * scale) / scale
}

final class Menu: UIViewController, UINavigationControllerDelegate {
  private var links = [UIButton]()
  private let heading = UILabel()

  override func viewDidLoad() {
    super.viewDidLoad()
    title = "PressCost"
    navigationItem.backButtonDisplayMode = .minimal
    view.backgroundColor = .systemBackground
    heading.font = .preferredFont(forTextStyle: .title1)
    heading.text = title
    view.addSubview(heading)

    for sheet in [false, true] {
      for count in sheet ? [0, 100, 300] : [0, 100, 300, 600] {
        let verb = sheet ? "Open a sheet" : "Push a page"
        let action = UIAction(title: "\(verb) of \(count) rows") { [weak self] _ in
          self?.open(count, sheet: sheet)
        }
        let link = UIButton(type: .system, primaryAction: action)
        link.contentHorizontalAlignment = .left
        link.titleLabel?.font = .preferredFont(forTextStyle: .body)
        view.addSubview(link)
        links.append(link)
      }
    }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let start = view.safeAreaInsets.top + 96
    let width = view.bounds.width - 40
    heading.frame = CGRect(x: 20, y: start, width: width, height: lineHeight(heading.font, in: view))
    var y = heading.frame.maxY + 14
    let height = lineHeight(.preferredFont(forTextStyle: .body), in: view) + 20
    for link in links {
      link.frame = CGRect(x: 20, y: y, width: width, height: height)
      y += height + 14
    }
  }

  func navigationController(_ nav: UINavigationController, willShow page: UIViewController, animated: Bool) {
    if page === self { nav.setNavigationBarHidden(true, animated: animated) }
  }

  private func open(_ count: Int, sheet: Bool) {
    guard let nav = navigationController else { return }
    let page = Rows(count: count, sheet: sheet)
    if sheet {
      nav.present(UINavigationController(rootViewController: page), animated: true)
    } else {
      nav.pushViewController(page, animated: true)
      nav.setNavigationBarHidden(false, animated: true)
    }
    page.showRows()
  }
}

final class Row: UIView {
  private let square = UIView()
  private let number = UILabel()
  private let detail = UILabel()

  override init(frame: CGRect) {
    super.init(frame: frame)
    square.backgroundColor = .systemFill
    square.layer.cornerRadius = 4
    number.font = .preferredFont(forTextStyle: .body)
    detail.font = number.font
    detail.text = "plain text"
    addSubview(square)
    addSubview(number)
    addSubview(detail)
  }

  required init?(coder: NSCoder) { fatalError("No storyboard") }

  func show(_ index: Int) {
    number.text = "Row \(index + 1)"
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    square.frame = CGRect(x: 16, y: bounds.midY - 10, width: 20, height: 20)
    number.sizeToFit()
    detail.sizeToFit()
    number.frame.origin = CGPoint(x: 44, y: bounds.midY - number.bounds.midY)
    detail.frame.origin = CGPoint(x: number.frame.maxX + 8, y: number.frame.minY)
  }
}

final class Cell: UITableViewCell {
  let row = Row(frame: .zero)

  override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
    super.init(style: style, reuseIdentifier: reuseIdentifier)
    isAccessibilityElement = true
    selectionStyle = .none
    contentView.addSubview(row)
  }

  required init?(coder: NSCoder) { fatalError("No storyboard") }

  override func layoutSubviews() {
    super.layoutSubviews()
    row.frame = contentView.bounds
  }
}

final class Rows: UIViewController, UITableViewDataSource {
  private let count: Int
  private var list: UIScrollView!
  private var rowHeight: CGFloat {
    max(20, lineHeight(.preferredFont(forTextStyle: .body), in: view)) + 12
  }

  init(count: Int, sheet: Bool) {
    self.count = count
    super.init(nibName: nil, bundle: nil)
    title = "\(count) rows"
    if sheet {
      let action = UIAction(title: "Close", image: UIImage(systemName: "xmark")) { [weak self] _ in
        self?.dismiss(animated: true)
      }
      let close = UIBarButtonItem(image: action.image, primaryAction: action)
      close.accessibilityLabel = "Close"
      navigationItem.leftBarButtonItem = close
    }
  }

  required init?(coder: NSCoder) { fatalError("No storyboard") }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    #if TABLE
      let t = UITableView(frame: .zero, style: .plain)
      t.separatorStyle = .none
      t.sectionHeaderTopPadding = 0
      t.estimatedRowHeight = 0
      t.rowHeight = rowHeight
      t.register(Cell.self, forCellReuseIdentifier: "row")
      list = t
    #else
      list = UIScrollView()
    #endif
    list.contentInsetAdjustmentBehavior = .never
    view.addSubview(list)
    setContentScrollView(list, for: .top)
  }

  func showRows() {
    loadViewIfNeeded()
    if let t = list as? UITableView {
      t.dataSource = self
      t.reloadData()
    } else {
      let height = rowHeight
      for i in 0..<count {
        let row = Row(frame: CGRect(x: 0, y: CGFloat(i) * height, width: list.bounds.width, height: height))
        row.autoresizingMask = .flexibleWidth
        row.show(i)
        list.addSubview(row)
      }
    }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    list.frame = view.bounds.inset(by: view.safeAreaInsets)
    if !(list is UITableView) {
      list.contentSize = CGSize(width: list.bounds.width, height: CGFloat(count) * rowHeight)
    }
  }

  func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { count }

  func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
    let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
    guard let cell = cell as? Cell else { preconditionFailure("Unknown registration") }
    cell.row.show(indexPath.row)
    cell.accessibilityLabel = "Row \(indexPath.row + 1)"
    cell.accessibilityValue = "plain text"
    return cell
  }
}
