func showMacCommandMenu(
  _ host: SessionView, _ opening: MacDialogOpening, _ invoker: UInt32?, _ explicit: Bool,
  _ anchor: MacPopoverHost.Anchor, _ point: NSPoint?, close: @escaping () -> Void
) -> Bool {
  let source: MacCommandMenu.Source =
    point != nil ? .context : (explicit || invoker == nil) ? .command : .invocation
  guard let menus = host.menuHostStorage as? MacMenuHost,
    let tracking = MacCommandMenu(
      host, panel: opening.node, source: source, owner: invoker, dismiss: close)
  else { return false }
  host.lastContextMenuItems = tracking.menu.items.map {
    ($0.isSeparatorItem ? "-" : $0.title, UInt32(clamping: $0.tag), $0.isEnabled,
      $0.attributedTitle != nil, $0.state == .on)
  }
  menus.openMenu = tracking
  opening.detach = { [weak menus, weak tracking] in
    guard let menus, let tracking, menus.openMenu === tracking else { return }
    menus.openMenu = nil
    tracking.menu.cancelTracking()
  }
  if ProcessInfo.processInfo.arguments.contains("--exact-background") { return true }
  let view = anchor.view
  let location =
    point ?? NSPoint(x: anchor.rect.minX, y: view.isFlipped ? anchor.rect.maxY : anchor.rect.minY)
  // Finish applying the opening and publishing its stack before entering
  // AppKit's nested tracking loop. A replacement opening owns its own close.
  onMenuRunLoop { [weak tracking] in
    guard let tracking else { return }
    defer { tracking.close() }
    if tracking.isCurrent(), view.window?.isKeyWindow == true {
      tracking.menu.popUp(positioning: nil, at: location, in: view)
    }
  }
  return true
}
