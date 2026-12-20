import UIKit

@main
final class MealApp: UIResponder, UIApplicationDelegate {}

final class MealScene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    let nav = UINavigationController(rootViewController: Meals(style: .insetGrouped))
    nav.navigationBar.prefersLargeTitles = true
    let window = UIWindow(windowScene: scene)
    window.rootViewController = nav
    self.window = window
    window.makeKeyAndVisible()
  }
}

// Use the table's own lift, clip and background. Supply only content and actions.
private final class Meals: UITableViewController {
  let contrast = ProcessInfo.processInfo.environment["MEAL_CONTRAST"] == "1"
  private lazy var rows: [UITableViewCell] = {
    if ProcessInfo.processInfo.environment["ONLY_MEAL"] == "1" { return [meal("Lunch", .green)] }
    return [
      meal("One: active background", .yellow), meal("Two: press opacity", .cyan),
      meal("Three: nothing", .magenta),
    ]
  }()
  private let status = UITableViewCell()
  private let note = UITableViewCell()
  private var marks = 0
  private var aimed = 0

  override func viewDidLoad() {
    super.viewDidLoad()
    title = "Rows"
    tableView.rowHeight = 60
    if contrast { tableView.backgroundColor = .blue }
    let field = UITextField()
    field.placeholder = "unused"
    field.accessibilityLabel = "Note"
    embed(field, in: note)
    showCount()
  }

  private func showCount() {
    var content = status.defaultContentConfiguration()
    content.text = "Marks \(marks) Aimed \(aimed)"
    status.contentConfiguration = content
  }

  private func embed(_ content: UIView, in cell: UITableViewCell) {
    content.translatesAutoresizingMaskIntoConstraints = false
    let view = cell.contentView
    view.addSubview(content)
    NSLayoutConstraint.activate([
      content.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
      content.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
      content.topAnchor.constraint(equalTo: view.topAnchor),
      content.bottomAnchor.constraint(equalTo: view.bottomAnchor),
    ])
  }

  private func mark() {
    marks += 1
    showCount()
  }

  private func meal(_ title: String, _ fill: UIColor) -> UITableViewCell {
    let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
    var content = cell.defaultContentConfiguration()
    content.directionalLayoutMargins = .zero
    content.text = title
    content.secondaryText = "100 kcal · 30 g"
    let button = UIButton(type: .system)
    button.setTitle("●", for: .normal)
    button.setTitleColor(UIColor(red: 221 / 255, green: 0.2, blue: 0.2, alpha: 1), for: .normal)
    button.accessibilityLabel = "Save place"
    button.addAction(UIAction { [weak self] _ in self?.mark() }, for: .primaryActionTriggered)
    button.widthAnchor.constraint(equalToConstant: 44).isActive = true
    let line = UIStackView(arrangedSubviews: [button, UIListContentView(configuration: content)])
    line.spacing = 6
    embed(line, in: cell)
    if contrast {
      // Distinct fills make both sides of the cell boundary measurable.
      var background = cell.defaultBackgroundConfiguration()
      background.backgroundColor = fill
      cell.backgroundConfiguration = background
    }
    return cell
  }

  override func numberOfSections(in tableView: UITableView) -> Int { 2 }

  override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
    section == 0 ? rows.count : 2
  }

  override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath)
    -> UITableViewCell
  {
    if indexPath.section == 0 { return rows[indexPath.row] }
    return indexPath.row == 0 ? status : note
  }

  override func tableView(
    _ tableView: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point: CGPoint
  ) -> UIContextMenuConfiguration? {
    guard indexPath.section != 1 else { return nil }
    return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [weak self] _ in
      func action(_ title: String, _ symbol: String) -> UIAction {
        UIAction(title: title, image: UIImage(systemName: symbol)) { [weak self] _ in self?.mark() }
      }
      return UIMenu(children: [action("Delete Entry", "trash"), action("Open Entry", "info.circle")])
    }
  }

  override func tableView(
    _ tableView: UITableView, willDisplayContextMenu configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    aimed += 1
    showCount()
  }

  override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
    guard indexPath.section != 1 else { return }
    let detail = UIViewController()
    detail.view.backgroundColor = .systemBackground
    detail.title = "Detail page"
    navigationController?.pushViewController(detail, animated: true)
  }
}
