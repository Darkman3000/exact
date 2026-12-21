import AppKit

@MainActor
private final class MacInspector {
  private var size: CGSize?
  private var split: NSSplitViewController?
  private var panes: [AppRoutePane] = []
  private var observations: [NSKeyValueObservation] = []
  private weak var host: SessionView?
  private(set) var measuring = false

  // AppKit keeps a text view's selection and marked text across windows.
  // A single-line field borrows a different editor in the destination.
  static func move(_ page: NSView, to parent: NSView, id: UInt32, in scene: Snapshot) {
    if page.superview === parent { return }
    let sheet = (page.window as? MacRouteSheet) ?? (parent.window as? MacRouteSheet)
    guard let from = page.window, let to = parent.window,
      let responder = from.firstResponder as? NSView, responder.isDescendant(of: page),
      from === to || scene.entries.contains(where: { $0.node == id && $0.visit == sheet?.visit })
    else {
      parent.addSubview(page)
      return
    }
    let editor = responder as? NSTextView
    let field = editor?.isFieldEditor == true ? editor?.delegate as? NSTextField : nil
    let selection = field == nil ? nil : editor?.selectedRange()
    let target = (field as NSView?) ?? responder
    parent.addSubview(page)
    if to.firstResponder === responder { return }
    guard target.window === to, !target.isHiddenOrHasHiddenAncestor,
      to.makeFirstResponder(target)
    else { return }
    sheet?.previous = nil
    if let selection, let current = field?.currentEditor() as? NSTextView,
      NSMaxRange(selection) <= current.string.utf16.count
    {
      current.setSelectedRange(selection)
    }
  }

  private struct Column {
    let owner: ExactContentOwnerId
    let route: UInt32
    let inspector: Bool
  }

  private var container: UInt32?
  private var hasInspector = false

  private func attachment(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) -> (NSView, CGRect) {
    if let parent = host.views[id] { return (parent, parent.bounds) }
    let (ancestor, frame, origin, grid) = host.placement(id, in: scene)
    return (ancestor, grid.snapRect(frame, origin: origin, in: ancestor))
  }

  func resized(_ host: SessionView) -> Bool {
    if let size, size != host.bounds.size { return true }
    guard let split, let session = host.session else { return false }
    if let container {
      guard let scene = host.snapshot else { return true }
      let (parent, frame) = attachment(host, scene, container)
      return parent !== split.view.superview || frame != split.view.frame
    }
    let row = macInspectorColumn(session)
    return !row.visible || split.view.frame.minX != CGFloat(row.x_px)
      || split.view.frame.width != CGFloat(row.width_px)
  }

  func reconcile(_ host: SessionView, _ snapshot: Snapshot, changed: Bool) -> Bool {
    guard changed || resized(host), let session = host.session, let window = host.window else {
      return false
    }
    let entries = snapshot.entries
    let base = entries.filter {
      $0.modal_group == 0 && $0.column < 3 && host.routeRoots.visible.contains($0.node)
    }
    guard let detail = base.last else {
      retire()
      return false
    }
    let info = entries.first {
      $0.outlet == detail.outlet && $0.presentation == ScenePresentation.inspector.rawValue
    }
    func owner(_ entry: ExactSceneEntry) -> ExactContentOwnerId? {
      snapshot.node(entry.node).map { ExactContentOwnerId(node: entry.node, generation: $0.generation) }
    }
    var columns: [Column] = []
    for entry in base where entry.outlet == detail.outlet {
      guard let id = owner(entry) else {
        retire()
        return false
      }
      let source = entries.last {
        $0.outlet == entry.outlet && $0.column == entry.column && $0.modal_group == 0
          && macColumnWidths[$0.route] != nil && entryPresentedStack($0) == entryPresentedStack(entry)
      }
      columns.append(Column(owner: id, route: source?.route ?? entry.route, inspector: false))
    }
    let bounded = columns.dropLast().contains { macColumnWidths[$0.route] != nil }
    let row = macInspectorColumn(session)
    var frame = CGRect(
      x: CGFloat(row.x_px), y: 0, width: CGFloat(row.width_px), height: host.bounds.height)
    var parent: NSView = host
    var root: UInt32?
    if bounded {
      // The entries’ containing block stays in document coordinates after attachment.
      guard let block = UInt32(exactly: snapshot.parent(detail.node)), snapshot.node(block) != nil
      else {
        retire()
        return false
      }
      (parent, frame) = attachment(host, snapshot, block)
      root = block
    } else {
      columns = Array(columns.suffix(1))
    }
    let panel = info.flatMap(owner)
    if row.visible && detail.column > 0 && row.column == detail.column, let info, let panel {
      columns.append(Column(owner: panel, route: info.route, inspector: true))
    }
    let inspecting = columns.last?.inspector == true
    if container != root || hasInspector != inspecting || columns.count != panes.count
      || !zip(panes, columns).allSatisfy({ $0.0.belongs(to: window, owner: $0.1.owner) })
    {
      retire()
    }
    let mounted = columns.count > 1 && layout(host, parent, columns, frame, bounded: bounded)
    if mounted {
      container = root
      hasInspector = inspecting
    } else {
      retire()
    }
    size = host.bounds.size
    let attach = mounted && inspecting
    if let info, let panel, attach != (info.column == 3) {
      let result = exact_session_attach_inspector(session, info.visit, panel, attach)
      if result > 0 { return true }
      if result == -2 {
        host.routeSheets.retryAttachment()
        return false
      }
      retire()
      return false
    }
    guard mounted else { return false }
    for pane in panes {
      if pane === panes.last && inspecting && host.routeSheets.front != nil { continue }
      if let id = pane.splitOwner, host.routeOwners.pane(id.node, id.generation) !== pane {
        _ = host.attachRoute(id, to: pane)
      }
    }
    sample()
    return false
  }

  private func layout(
    _ host: SessionView, _ parent: NSView, _ columns: [Column], _ frame: CGRect, bounded: Bool
  ) -> Bool {
    guard frame.width > 0 && frame.height > 0 else { return false }
    if split == nil {
      self.host = host
      let controller = NSSplitViewController()
      controller.splitView.isVertical = true
      controller.splitView.dividerStyle = .thin
      controller.view.frame = frame
      for (index, column) in columns.enumerated() {
        let pane = AppRoutePane(frame: controller.view.bounds)
        pane.anchorsTrailing = bounded && index + 1 == columns.count
        pane.clipsToBounds = true
        pane.splitOwner = column.owner
        pane.split = controller.splitView
        let child = NSViewController()
        child.view = pane
        let item: NSSplitViewItem
        if column.inspector {
          item = NSSplitViewItem(inspectorWithViewController: child)
        } else if bounded && index == 0 {
          item = NSSplitViewItem(sidebarWithViewController: child)
        } else {
          item = NSSplitViewItem(viewController: child)
        }
        if bounded && index + 1 < columns.count, let spec = macColumnWidths[column.route] {
          item.minimumThickness = spec.min
          item.maximumThickness = spec.max
          item.preferredThicknessFraction = min(1, spec.width / frame.width)
        }
        item.canCollapse = false
        controller.addSplitViewItem(item)
        panes.append(pane)
        observations.append(pane.observe(\.safeAreaInsets) { view, _ in view.needsLayout = true })
        pane.onLayout = { [weak self] in
          guard let self, self.host?.routeSheets.transitioning == false else { return }
          self.measure()
        }
      }
      if bounded {
        let key = columns.map { String($0.route) }.joined(separator: ".")
        controller.splitView.autosaveName = .init("Exact.routes." + key)
      }
      split = controller
    }
    guard let split else { return false }
    if split.view.superview !== parent {
      let sibling = columns.compactMap { host.views[$0.owner.node] }.first { $0.superview === parent }
      parent.addSubview(split.view, positioned: .below, relativeTo: sibling)
    }
    if split.view.frame != frame { split.view.frame = frame }
    split.view.layoutSubtreeIfNeeded()
    return split.splitViewItems.allSatisfy {
      !$0.isCollapsed && $0.viewController.view.bounds.width > 0
    }
  }

  func measure() {
    guard !measuring, split != nil else { return }
    measuring = true
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      self.measuring = false
      self.sample()
    }
  }

  private func sample() {
    guard let host, !host.retired else { return }
    for pane in panes {
      guard let id = pane.splitOwner,
        host.routeOwners.pane(id.node, id.generation) === pane
      else { continue }
      host.reportRoute(id, content: pane)
    }
  }

  func retire() {
    size = nil
    observations.removeAll()
    if hasInspector, let host, let pane = panes.last, let panel = pane.splitOwner,
      host.routeOwners.pane(panel.node, panel.generation) === pane
    {
      saveMacInspectorReader(host, panel)
    }
    for pane in panes {
      pane.onLayout = nil
      if let host, let id = pane.splitOwner, host.detachRoute(id, from: pane) {
        host.reportRoute(id, content: nil)
      }
    }
    container = nil
    hasInspector = false
    panes.removeAll()
    split?.view.removeFromSuperview()
    split = nil
    host = nil
  }
}
