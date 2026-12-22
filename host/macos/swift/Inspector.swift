import AppKit

@MainActor
private final class MacInspector {
  private var size: CGSize?
  private var split: NSSplitViewController?
  private var panes: [AppRoutePane] = []
  private var sources: [UInt32] = []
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
    else { return parent.addSubview(page) }
    let editor = responder as? NSTextView
    let field = editor?.isFieldEditor == true ? editor?.delegate as? NSTextField : nil
    let selection = field == nil ? nil : editor?.selectedRange()
    let target = (field as NSView?) ?? responder
    parent.addSubview(page)
    if to.firstResponder === responder { return }
    guard target.window === to, !target.isHiddenOrHasHiddenAncestor, to.makeFirstResponder(target)
    else { return }
    sheet?.previous = nil
    if let selection, let current = field?.currentEditor() as? NSTextView,
      NSMaxRange(selection) <= current.string.utf16.count
    {
      current.setSelectedRange(selection)
    }
  }

  private typealias Column = (owner: ExactContentOwnerId, route: UInt32, inspector: Bool)

  private var container: UInt32?
  private var hasInspector = false

  private func placement(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) -> (NSView, CGRect) {
    if let parent = host.views[id] { return (parent, parent.bounds) }
    let (ancestor, frame, origin, grid) = host.placement(id, in: scene)
    return (ancestor, grid.snapRect(frame, origin: origin, in: ancestor))
  }

  func resized(_ host: SessionView) -> Bool {
    if let size, size != host.bounds.size { return true }
    guard let split, let session = host.session else { return false }
    if let container {
      guard let scene = host.snapshot else { return true }
      let (parent, frame) = placement(host, scene, container)
      return parent !== split.view.superview || frame != split.view.frame
    }
    let row = macInspectorColumn(session)
    return !row.visible || split.view.frame.minX != CGFloat(row.x_px)
      || split.view.frame.width != CGFloat(row.width_px)
  }

  func reconcile(_ host: SessionView, _ snapshot: Snapshot, changed: Bool) -> Bool {
    guard changed || resized(host), let session = host.session, let window = host.window
    else { return false }
    let entries = snapshot.entries
    let sidebar = host.routeRoots.mountedSidebar
    // Entry order is local to each stack. A new detail can precede its source.
    let base = entries.filter {
      $0.modal_group == 0 && $0.column < 3 && host.routeRoots.visible.contains($0.node)
    }.sorted {
      $0.column == $1.column ? $0.node == sidebar && $1.node != sidebar : $0.column < $1.column
    }
    guard let detail = base.last else { return retire() }
    let info = entries.first {
      $0.outlet == detail.outlet && $0.presentation == ScenePresentation.inspector.rawValue
    }
    func owner(_ entry: ExactSceneEntry) -> ExactContentOwnerId? {
      snapshot.node(entry.node).map { .init(node: entry.node, generation: $0.generation) }
    }
    var columns: [Column] = []
    let rows = base.filter { $0.outlet == detail.outlet }
    // Keep both panes mounted while the sidebar slides over a shared logical column.
    let folded = rows.count > 1 && rows[0].node == sidebar && rows[0].column == rows[1].column
    for entry in rows {
      guard let id = owner(entry) else { return retire() }
      let source = entries.last {
        $0.outlet == entry.outlet && $0.column == entry.column && $0.modal_group == 0
          && (!folded || ($0.node == sidebar) == (entry.node == sidebar))
          && macColumnWidths[$0.route] != nil
          && entryPresentedStack($0) == entryPresentedStack(entry)
      }
      columns.append((id, source?.route ?? entry.route, false))
    }
    let bounded = columns.dropLast().contains { macColumnWidths[$0.route] != nil }
    let row = macInspectorColumn(session)
    let root = bounded ? UInt32(exactly: snapshot.parent(detail.node)) : nil
    guard !bounded || root.flatMap({ snapshot.node($0) }) != nil else { return retire() }
    if !bounded { columns = Array(columns.suffix(1)) }
    let (parent, frame) =
      root.map { placement(host, snapshot, $0) } ?? (
        host,
        CGRect(x: CGFloat(row.x_px), y: 0, width: CGFloat(row.width_px), height: host.bounds.height)
      )
    let panel = info.flatMap(owner)
    // The Info root owns attachment. Its visible page owns the native bounds.
    if row.visible && detail.column > 0 && row.column == detail.column, let info, let panel {
      let page = entries.last {
        $0.outlet == info.outlet && $0.column == 3 && host.routeRoots.visible.contains($0.node)
          && entryPresentedStack($0) == entryPresentedStack(info)
      }
      columns.append((page.flatMap(owner) ?? panel, info.route, true))
    }
    let inspecting = columns.last?.inspector == true
    let layouts = columns.dropLast().map(\.route)
    if container != root || hasInspector != inspecting || sources != layouts
      || split?.view.window !== window
      || zip(panes, columns).contains(where: { $1.inspector && !$0.belongs(to: window, owner: $1.owner) })
    {
      retire()
    }
    // Reuse the native divider across visits to the same split.
    for (pane, column) in zip(panes, columns) where !pane.belongs(to: window, owner: column.owner) {
      detach(pane)
      pane.splitOwner = column.owner
    }
    if columns.count > 1 && layout(host, parent, columns, frame, bounded: bounded, folded: folded) {
      let tab = entryPresentedStack(detail)
      host.routeRoots.mountedSidebar = bounded && (tab == 0 || tab == columns[0].route)
        ? columns[0].owner.node : nil
      sources = layouts
      container = root
      hasInspector = inspecting
    } else {
      retire()
    }
    size = host.bounds.size
    var leadingColumns: UInt32 = 0
    var coverageChanged = false
    if hasInspector, let split {
      for (entry, item) in zip(rows, split.splitViewItems.dropLast(2)) {
        // A logical fold shares its column with a live page. Cover only whole columns.
        if folded && entry.node == sidebar { continue }
        if item.isCollapsed { leadingColumns = entry.column + 1 }
        let cover: ExactSceneCovered? = snapshot.row(entry.node, .covered)
        if item.isCollapsed != (cover?.whole == 1) { coverageChanged = true }
      }
    }
    if let info, let panel, hasInspector != (info.column == 3) || coverageChanged {
      let result = exact_session_place_inspector(
        session, info.visit, panel, hasInspector, leadingColumns)
      if result > 0 { return true }
      if result != -2 { return retire() }
      host.routeSheets.retryAttachment()
      return false
    }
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
    _ host: SessionView, _ parent: NSView, _ columns: [Column], _ frame: CGRect,
    bounded: Bool, folded: Bool
  ) -> Bool {
    guard frame.width > 0 && frame.height > 0 else { return false }
    if split == nil {
      self.host = host
      let controller = NSSplitViewController()
      controller.splitView.isVertical = true
      controller.splitView.dividerStyle = .thin
      controller.view.frame = frame
      var remaining = controller.view.bounds
      for (index, column) in columns.enumerated() {
        let hasDetail = index + 1 < columns.count && !columns[index + 1].inspector
        let spec = bounded && hasDetail ? macColumnWidths[column.route] : nil
        let divider = controller.splitView.dividerThickness
        // Give the detail at least the source's minimum readable width when possible.
        let width = spec.map { spec in
          min(spec.width, max(spec.min, remaining.width - spec.min - divider))
        } ?? remaining.width / CGFloat(columns.count - index)
        let pane = AppRoutePane(frame: remaining.divided(atDistance: width, from: .minXEdge).slice)
        remaining = remaining.divided(atDistance: width + divider, from: .minXEdge).remainder
        pane.anchorsTrailing = column.inspector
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
          item.collapseBehavior = .preferResizingSiblingsWithFixedSplitView
        } else {
          item = NSSplitViewItem(viewController: child)
        }
        if let spec {
          item.holdingPriority = index == 0 ? .defaultHigh : .init(251)
          item.minimumThickness = spec.min
          item.maximumThickness = spec.max
          item.automaticMaximumThickness = spec.width
          item.preferredThicknessFraction = min(1, spec.width / frame.width)
        } else if bounded, !column.inspector, index > 0,
          let source = macColumnWidths[columns[index - 1].route]
        {
          // A stored source width from a larger window must leave room for the detail.
          item.minimumThickness = min(width, source.min)
        }
        item.canCollapse = false
        controller.addSplitViewItem(item)
        panes.append(pane)
        observations.append(pane.observe(\.safeAreaInsets) { view, _ in view.needsLayout = true })
        pane.onLayout = { [weak self] in self?.measure() }
      }
      if bounded {
        let key = columns.dropLast().map { column in
          "\(column.route)-\(macColumnWidths[column.route]?.width ?? 0)"
        }.joined(separator: ".")
        controller.splitView.autosaveName = .init("Exact.panes." + key)
      }
      split = controller
    }
    guard let split else { return false }
    if split.view.superview !== parent {
      let sibling = columns.compactMap { host.views[$0.owner.node] }.first {
        $0.superview === parent
      }
      parent.addSubview(split.view, positioned: .below, relativeTo: sibling)
    }
    if split.view.frame != frame { split.view.frame = frame }
    let items = split.splitViewItems
    var collapsed = bounded && folded ? 1 : 0
    if bounded, items.count >= 3, columns.last?.inspector == true, let inspector = items.last {
      let detail = items[items.count - 2]
      if detail.minimumThickness < 0 { detail.minimumThickness = inspector.minimumThickness }
      // Only dividers between ordinary columns consume space. Keep the panes mounted
      // so AppKit can restore their divider positions when the columns fit.
      var available = frame.width - CGFloat(items.count - 3) * split.splitView.dividerThickness
      for (index, item) in items.enumerated().reversed() {
        available -= max(0, item.minimumThickness)
        let hide = available < 0
        if hide && (item === detail || item === inspector) { return false }
        if hide { collapsed = max(collapsed, items.count - index) }
      }
    }
    for (index, item) in items.enumerated() where item.isCollapsed != (index < collapsed) {
      if index == 0, size == host.bounds.size, host.routeRoots.mountedSidebar == columns[0].owner.node,
        !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
      {
        item.animator().isCollapsed = index < collapsed
      } else {
        item.isCollapsed = index < collapsed
      }
    }
    split.view.layoutSubtreeIfNeeded()
    return items.dropFirst(collapsed).allSatisfy {
      !$0.isCollapsed && $0.viewController.view.bounds.width > 0
    }
  }

  func measure() {
    guard !measuring, split != nil, host?.routeSheets.transitioning == false else { return }
    measuring = true
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      self.measuring = false
      self.sample()
    }
  }

  private func sample() {
    guard let host, !host.retired, let split else { return }
    for (pane, item) in zip(panes, split.splitViewItems) {
      guard let id = pane.splitOwner, host.routeOwners.pane(id.node, id.generation) === pane
      else { continue }
      host.reportRoute(id, content: item.isCollapsed ? nil : pane)
    }
  }

  private func detach(_ pane: AppRoutePane) {
    if let host, let id = pane.splitOwner, host.detachRoute(id, from: pane) {
      host.reportRoute(id, content: nil)
    }
    pane.originalMask = nil
  }

  @discardableResult func retire() -> Bool {
    host?.routeRoots.mountedSidebar = nil
    size = nil
    observations.removeAll()
    if hasInspector, let host, let pane = panes.last, let panel = pane.splitOwner,
      host.routeOwners.pane(panel.node, panel.generation) === pane
    {
      saveMacInspectorReader(host, panel)
    }
    for pane in panes {
      pane.onLayout = nil
      detach(pane)
    }
    container = nil
    sources.removeAll()
    hasInspector = false
    panes.removeAll()
    split?.view.removeFromSuperview()
    split = nil
    host = nil
    return false
  }
}
