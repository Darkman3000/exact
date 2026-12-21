// Decoding can complete after the revision that attached the button. Consult the
// current parent so a reused image cannot update its previous owner.
func refreshMacMenuImage(_ host: SessionView, _ child: UInt32) {
  guard let snapshot = host.snapshot else { return }
  let menus = host.menuHostStorage as? MacMenuHost
  if let item = menus?.openMenu?.icons[child] {
    item.image = macMenuImage(host, snapshot, child)
  }
  if let item = macStatusMenuIcon(host, child) {
    item.image = macMenuImage(host, snapshot, child)
  }
  guard let id = UInt32(exactly: snapshot.parent(child)),
    let button = macStatusButton(host, id), let image = macStatusImage(host, snapshot, id)
  else { return }
  button.image = image
  button.imagePosition = .imageOnly
  button.title = ""
}

func macStatusImage(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) -> NSImage? {
  for child in snapshot.children(id) {
    if let image = macMenuImage(host, snapshot, child) { return image }
  }
  return nil
}

func macMenuImage(_ host: SessionView, _ snapshot: Snapshot, _ child: UInt32) -> NSImage? {
  let source: ExactSceneImageSource? = snapshot.row(child, .imagesource)
  let image: NSImage?
  if source?.kind == 2 {
    let name = snapshot.sideText(child, .imagesource)
    image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.copy() as? NSImage
  } else if let view = host.views[child] as? SceneImageView, let bitmap = view.currentImage {
    let scale = 18 / CGFloat(max(bitmap.width, bitmap.height))
    image = NSImage(
      cgImage: bitmap,
      size: NSSize(
        width: CGFloat(bitmap.width) * scale, height: CGFloat(bitmap.height) * scale))
  } else if let view = host.views[child], isMacVectorView(view) {
    image = statusVector(view)
  } else {
    return nil
  }
  image?.isTemplate = true
  return image
}

// Rasterize at twice the menu-bar size, irrespective of the authored canvas size.
private func statusVector(_ view: NSView) -> NSImage? {
  let size = view.bounds.size
  guard size.width > 0, size.height > 0, let layer = view.layer,
    let context = macBitmapContext(36, 36)
  else { return nil }
  view.layoutSubtreeIfNeeded()
  let scale = 36 / max(size.width, size.height)
  context.translateBy(x: 18, y: 18)
  context.scaleBy(x: scale, y: -scale)
  context.translateBy(x: -size.width / 2, y: -size.height / 2)
  layer.render(in: context)
  guard let bitmap = context.makeImage() else { return nil }
  return NSImage(cgImage: bitmap, size: NSSize(width: 18, height: 18))
}
