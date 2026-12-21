@MainActor func addMacApplicationItems(_ menu: NSMenu) -> String {
  let title =
    Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
    ?? ProcessInfo.processInfo.processName
  menu.addItem(
    withTitle: "About \(title)", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)),
    keyEquivalent: "")
  menu.addItem(.separator())
  let services = NSMenu(title: "Services")
  menu.addItem(withTitle: services.title, action: nil, keyEquivalent: "").submenu = services
  NSApp.servicesMenu = services
  menu.addItem(.separator())
  menu.addItem(withTitle: "Hide \(title)", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
  menu.addItem(
    withTitle: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)),
    keyEquivalent: "h").keyEquivalentModifierMask = [.command, .option]
  menu.addItem(withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
  menu.addItem(.separator())
  return title
}
