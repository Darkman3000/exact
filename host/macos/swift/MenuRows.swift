/// The represented route stays with the native item AppKit highlighted.
private func mount(_ node: ExactSceneNode) -> String { "\(node.node).\(node.generation)" }

final class MacCommandMenu: MacTrackingMenu {
  enum Source: String { case context, command, invocation }

  let menu: NSMenu
  private weak var host: SessionView?
  private let panel: UInt32
  private let source: Source
  private let owner: UInt32?
  private let generation: UInt32?
  private let panelGeneration: UInt32
  private let dismiss: (() -> Void)?
  private var retiring = false
  private(set) var observed = Set<UInt32>()
  private(set) var icons = [UInt32: NSMenuItem]()

  init?(
    _ host: SessionView, panel: UInt32, source: Source, owner: UInt32?,
    dismiss: (() -> Void)? = nil
  ) {
    guard let snapshot = host.snapshot, let node = snapshot.node(panel) else { return nil }
    self.host = host
    self.panel = panel
    self.source = source
    self.owner = owner
    self.generation = owner.flatMap { snapshot.node($0)?.generation }
    self.panelGeneration = node.generation
    self.dismiss = dismiss
    menu = NSMenu(title: snapshot.name(panel))
    if !project(snapshot, creating: true) { return nil }
  }

  private func owns(_ snapshot: Snapshot) -> Bool {
    guard !retiring, snapshot.node(panel)?.generation == panelGeneration else { return false }
    guard let owner else { return source == .command }
    guard let node = snapshot.node(owner), node.generation == generation,
      node.flags & SceneFlag.disabled == 0, !snapshot.inert(owner)
    else { return false }
    switch source {
    case .command: return true
    case .context: return snapshotContextMenuTarget(snapshot, owner) == panel
    case .invocation:
      let inv: ExactSceneInvocation? = snapshot.row(owner, .invocation)
      return inv?.target == panel && (inv?.command == 4 || inv?.command == 6)
    }
  }

  private func project(_ snapshot: Snapshot, creating: Bool) -> Bool {
    guard let host else { return false }
    var visited = Set<UInt32>()
    observed.removeAll(keepingCapacity: true)
    icons.removeAll(keepingCapacity: true)

    func read(_ id: UInt32, into menu: NSMenu, via route: String) -> Bool {
      guard visited.insert(id).inserted, snapshot.role(id) == .menu,
        let root = snapshot.node(id), let panel: ExactSceneDialog = snapshot.row(id, .dialog),
        panel.kind == 3
      else { return false }
      if creating { menu.autoenablesItems = false }
      let displayed = creating ? [] : menu.items
      observed.insert(id)
      let path = route + "/" + mount(root)
      var index = 0
      var pending = Array(snapshot.children(id).reversed())
      while let sub = pending.popLast() {
        observed.insert(sub)
        guard let node = snapshot.node(sub) else { continue }
        if snapshot.row(sub, .dialog) as ExactSceneDialog? != nil { continue }
        let role = snapshot.role(sub)
        let part: ExactSceneDialogPart? = snapshot.row(sub, .dialogpart)
        if role == .separator {
          if creating {
            menu.addItem(.separator())
          } else if index >= displayed.count || !displayed[index].isSeparatorItem {
            return false
          }
          index += 1
          continue
        }
        guard role == .menuitem || role == .menuitemcheckbox || role == .menuitemradio
          || (role == .button && part?.part == 4)
        else {
          // Preserve the authored popover when it contains interactive controls.
          if node.flags & SceneFlag.pressable != 0 || node.kind == SceneKind.field.rawValue
            || role == .combobox || role == .slider || role == .listbox
          {
            return false
          }
          pending.append(contentsOf: snapshot.children(sub).reversed())
          continue
        }
        guard node.width > 0, node.height > 0 else { continue }
        let name = snapshot.name(sub)
        let label = name.isEmpty ? snapshot.text(sub) : name
        let title = label.isEmpty ? "Action" : label
        let branch = path + "/" + mount(node)
        let identity = branch + " " + title
        let item: NSMenuItem
        if creating {
          item = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
          item.representedObject = identity
          item.tag = Int(sub)
        } else {
          guard index < displayed.count, displayed[index].representedObject as? String == identity
          else { return false }
          item = displayed[index]
        }
        index += 1
        if let inv: ExactSceneInvocation = snapshot.row(sub, .invocation),
          inv.target != id, inv.command == 4 || inv.command == 6, snapshot.role(inv.target) == .menu
        {
          if creating { item.submenu = NSMenu(title: title) }
          guard let submenu = item.submenu, read(inv.target, into: submenu, via: branch)
          else { return false }
        } else {
          guard item.submenu == nil else { return false }
          item.action = #selector(MacMenuHost.selectPopoverCommand(_:))
          item.target = menus
        }
        let authored: ExactSceneAuthored? = snapshot.row(sub, .authored)
        item.state = (authored?.state ?? 0) & macChoiceMask != 0 ? .on : .off
        item.isEnabled = node.flags & SceneFlag.disabled == 0 && !snapshot.inert(sub)
        item.setAccessibilityIdentifier(host.testIds[sub] ?? "")
        item.toolTip = macAdvisoryTitle(snapshot, sub)
        if #available(macOS 14, *) { item.subtitle = item.toolTip }
        if part?.style == 2 && item.isEnabled {
          var destructive = title
          // Older AppKit hides the subtitle when the title has attributes.
          if #unavailable(macOS 15), let detail = item.toolTip { destructive += "\n" + detail }
          item.attributedTitle = NSAttributedString(
            string: destructive, attributes: [.foregroundColor: NSColor.systemRed])
        } else {
          item.attributedTitle = nil
        }
        let descendants = snapshot.subtree([sub])
        observed.formUnion(descendants)
        let icon = descendants.first { id in
          guard let kind = snapshot.node(id)?.kind else { return false }
          return isImageSceneKind(kind) || isSvgSceneKind(kind)
        }
        if let icon {
          icons[icon] = item
          item.image = macMenuImage(host, snapshot, icon)
        } else {
          item.image = nil
        }
      }
      return index == menu.numberOfItems - (menu === self.menu ? systemItems : 0)
    }

    let from = owner.flatMap { snapshot.node($0) }.map(mount) ?? "-"
    return read(panel, into: menu, via: "menu:" + source.rawValue + "/" + from)
  }

  // A status menu can append a separator and the system Quit command.
  var systemItems = 0
  private var menus: MacMenuHost? { host?.menuHostStorage as? MacMenuHost }

  func isCurrent() -> Bool {
    guard let host, !host.retired, let snapshot = host.snapshot, owns(snapshot) else { return false }
    guard menus?.openMenu === self || macStatusProjection(host, menu) === self else { return false }
    return project(snapshot, creating: false)
  }

  func close() {
    if menus?.openMenu === self { dismiss?() }
  }

  func sync(_ snapshot: Snapshot, _ changed: Set<UInt32>, _ removed: [UInt32], _ refresh: Bool) {
    if owns(snapshot) {
      if !refresh && observed.isDisjoint(with: changed) && observed.isDisjoint(with: removed) {
        return
      }
      if project(snapshot, creating: false) { return }
    }
    // Deliver close after the host acknowledges the revision retiring this item.
    guard !retiring else { return }
    retiring = true
    menu.cancelTracking()
    onMenuRunLoop { [weak self] in self?.close() }
  }
}

extension MacMenuHost {
  @objc func selectPopoverCommand(_ sender: NSMenuItem) {
    guard let host, var root = sender.menu else { return }
    var ancestors = [NSMenuItem]()
    while let parent = root.supermenu {
      guard let branch = parent.items.first(where: { $0.submenu === root }) else { return }
      ancestors.append(branch)
      root = parent
    }
    let active = openMenu?.menu === root ? openMenu as? MacCommandMenu : nil
    guard let projection = active ?? macStatusProjection(host, root),
      let activation = sender.representedObject as? String, let id = UInt32(exactly: sender.tag)
    else { return }
    defer { projection.close() }
    _ = host.performAccessiblePress(id, menuActivation: activation) {
      projection.isCurrent() && sender.isEnabled && ancestors.allSatisfy(\.isEnabled)
    }
  }
}

func onMenuRunLoop(_ work: @escaping () -> Void) {
  let loop = CFRunLoopGetMain()
  CFRunLoopPerformBlock(loop, CFRunLoopMode.commonModes.rawValue, work)
  CFRunLoopWakeUp(loop)
}
