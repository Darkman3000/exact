extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing popover window or wrong engine")
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else { fatalError("waiting for \(label) \(host.sessionError())") }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    until("first frame") { host.firstFrameTime != nil }
    guard let scene = host.snapshot, let dialogs = host.dialogHostStorage as? MacDialogHost,
      let bar = NSApp.mainMenu
    else { fatalError("missing presentation") }
    func find(_ name: String) -> UInt32 {
      guard let id = host.testIds.first(where: { $0.value == name })?.key else { fatalError(name) }
      return id
    }
    let popover = find("options")
    let anchor = find("anchor")
    let counts = find("counts")
    func press(_ name: String) {
      guard host.performAccessiblePress(find(name)) else { fatalError(name) }
    }
    func check(_ value: String, open: Bool) {
      until(value) { scene.text(counts) == value }
      guard dialogs.openDialogIds == (open ? [popover] : []), host.views[popover]?.isHidden == !open
      else { fatalError("visibility at \(value)") }
    }
    func menu() -> NSMenuItem? {
      bar.items.first { $0.submenu?.title == "Actions" }?.submenu?.items.first
    }
    precondition(menu() == nil)
    window.becomeKey()
    guard let item = menu(), let action = item.action, let target = item.target else {
      fatalError("missing command in key window")
    }
    window.resignKey()
    precondition(menu() == nil)
    _ = NSApp.sendAction(action, to: target, from: item)
    window.becomeKey()
    let generation = scene.node(popover)!.generation
    func expectRefusal(_ source: UInt32, staleTarget: UInt32 = 0, staleSource: UInt32 = 0) {
      dialogs.applyDialogCommands([
        MacDialogCommand(
          target: popover, action: 4, generation: generation + staleTarget,
          source: source, sourceGeneration: scene.node(source)!.generation + staleSource)
      ])
      precondition(dialogs.openDialogIds.isEmpty && dialogs.presentedCount == 0)
    }
    expectRefusal(anchor, staleTarget: 1)
    expectRefusal(anchor, staleSource: 1)
    expectRefusal(find("inert"))
    expectRefusal(find("sheet"))
    let view = host.views[anchor]!
    let parentView = view.superview!
    let size = view.frame.size
    view.setFrameSize(.zero)
    expectRefusal(anchor)
    view.setFrameSize(size)
    view.removeFromSuperview()
    expectRefusal(anchor)
    parentView.addSubview(view)
    guard let current = menu(), let command = current.action,
      NSApp.sendAction(command, to: current.target, from: current)
    else { fatalError("key window menu command") }
    check("1/0/0", open: true)
    precondition(dialogs.popoverSource(popover) == find("plain"))
    let anchored = host.views[popover]!.superview!.frame
    let button = host.views[find("plain")]!
    let rect = button.convert(button.bounds, to: host)
    precondition(anchored.minY == floor(rect.maxY + 6))
    press("cycle")
    check("1/0/1", open: true)
    precondition(dialogs.popoverSource(popover) == anchor)
    precondition(dialogs.presentedCount == 2)
    press("hide")
    check("1/1/1", open: false)
    precondition(dialogs.popoverSource(popover) == nil)
    press("plain")
    check("2/1/1", open: true)
    precondition(dialogs.popoverSource(popover) == nil)
    precondition(dialogs.presentedCount == 3)
    precondition(host.views[popover]!.superview!.frame != anchored)
    let escape = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
      windowNumber: window.windowNumber, context: nil, characters: "\u{1B}",
      charactersIgnoringModifiers: "\u{1B}", isARepeat: false, keyCode: 53)!
    precondition(host.dispatchMacKeyEvent(escape))
    check("2/2/1", open: false)
    let box = find("layoutBox")
    let placement = host.placement(box, in: scene)
    precondition(host.views[box] == nil && !placement.frame.isEmpty)
    press("layout")
    check("3/2/1", open: true)
    precondition(dialogs.popoverSource(popover) == box)
    let overlay = host.views[popover]!.superview!.frame
    let boxRect = placement.parent.convert(placement.frame, to: host)
    precondition(overlay.minY == floor(boxRect.maxY + 6))
    press("hide")
    check("3/3/1", open: false)

    let sheet = find("sheet")
    press("nested")
    until("popover over sheet") { scene.text(counts) == "4/3/1" }
    precondition(dialogs.openDialogIds == [sheet, popover])
    dialogs.dismissDialog(sheet, notifyClose: true)
    check("4/4/1", open: false)
    precondition(scene.node(popover)?.generation == generation)

    if !macCoreOffMain {
      press("search")
      until("focus hides search") { scene.text(find("focusPair")) == "closed,closed" }
      precondition(dialogs.openDialogIds.isEmpty)
    }
    press("anchor")
    check("5/4/1", open: true)
    dialogs.popoverClosedByPlatform(popover)
    dialogs.popoverClosedByPlatform(popover)
    check("5/5/1", open: false)
    press("reopen")
    check("6/5/1", open: true)
    press("remove")
    until("removed") { scene.node(popover) == nil }
    dialogs.popoverClosedByPlatform(popover)
    precondition(dialogs.openDialogIds.isEmpty && scene.text(counts) == "6/5/1")

    guard let menus = host.menuHostStorage as? MacMenuHost else { fatalError("missing menus") }
    func submenu(_ title: String) -> NSMenu {
      until(title) { menus.activeContextMenu?.items.first?.title == title }
      precondition(dialogs.openDialogIds == [find("command-panel")])
      precondition(host.views[find("command-panel")]?.window == nil)
      let root = menus.activeContextMenu!.items[0]
      precondition(root.action == nil && root.accessibilityIdentifier() == "more-branch")
      let timer = root.submenu!.items[0]
      precondition(timer.action == nil && timer.accessibilityIdentifier() == "timer-branch")
      let menu = timer.submenu!
      let row = menu.items[0]
      precondition(row.accessibilityIdentifier() == "discard")
      precondition(menu.items.count == 1 && row.title == "Discard" && row.state == .on)
      precondition(row.image != nil && row.attributedTitle != nil)
      if #available(macOS 14, *) { precondition(row.subtitle == "Local copy") }
      return menu
    }
    press("commands")
    submenu("Click").performActionForItem(at: 0)
    until("leaf opened its sheet") {
      scene.text(find("selection")) == "Click/1" && dialogs.openDialogIds == [sheet]
    }
    dialogs.dismissDialog(sheet, notifyClose: true)
    precondition(host.triggerContextMenu(for: find("commands"), at: .zero))
    let held = submenu("Context")
    // Keep the old target alive to exercise its eligibility check after dismissal.
    withExtendedLifetime(held.items[0].target) {
      press("retire")
      until("retired") { dialogs.openDialogIds.isEmpty && menus.activeContextMenu == nil }
      held.performActionForItem(at: 0)
    }
    precondition(scene.text(find("selection")) == "Context/1")
    window.resignKey()
    precondition(menu() == nil)
  }
}
