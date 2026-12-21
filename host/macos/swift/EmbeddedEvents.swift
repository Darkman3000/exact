extension ExactMacAppDelegate {
  @MainActor func application(_ application: NSApplication, open urls: [URL]) {
    guard let url = urls.last else { return }
    startIfNeeded()
    if let sessionView { openMacServiceURL(sessionView, url) }
  }

  @MainActor func application(
    _ application: NSApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data
  ) {
    macServicePushToken(token)
  }

  @MainActor func application(
    _ application: NSApplication, didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    macServicePushToken(nil)
  }
}

@MainActor func bindMacServicePaste(_ item: NSMenuItem, _ app: ExactMacAppDelegate) {
  item.target = app
  item.action = #selector(ExactMacAppDelegate.pasteFromServices(_:))
}

extension ExactMacAppDelegate {
  @MainActor @objc fileprivate func pasteFromServices(_ sender: Any?) {
    if let sessionView { pasteMacService(sessionView, sender) }
  }
}

// A provider can still be inside the current take. Queued teardown closes it.
@inline(__always) func retireMacCalls(_ view: SessionView) {}
