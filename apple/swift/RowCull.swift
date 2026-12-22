import UIKit

// Opt-in by `apple.cullRows` in app.json (expo/exact#8564, LLP 1172.002 E6). Core Animation
// walks every layer of a long list on every frame, so a vertical list hides the content that
// lies wholly outside its port and a margin. Only the render tree changes: a culled scene
// view still answers `isHidden == false`, so accessibility, focus and the scene's own reads
// still reach it, and VoiceOver scrolls it in like any other row. Hit testing reads the
// layer and skips it. A row's overflow more than the margin beyond its frame is hidden with it.
private let margin: CGFloat = 200
private var culledKey = 0
private let cullingScrolls = NSHashTable<SceneScroll>.weakObjects()
private var sharing = false

@MainActor private func culledLayers(_ scroll: SceneScroll) -> NSHashTable<CALayer> {
  if let table = objc_getAssociatedObject(scroll, &culledKey) as? NSHashTable<CALayer> {
    return table
  }
  let table = NSHashTable<CALayer>.weakObjects()
  objc_setAssociatedObject(scroll, &culledKey, table, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  cullingScrolls.add(scroll)
  return table
}

// Whether the cull hid this layer and the scene has not written its `isHidden` since.
@MainActor private func isCulled(_ layer: CALayer, _ table: NSHashTable<CALayer>) -> Bool {
  switch layer.delegate {
  case let box as SceneBox: return box.culled
  case let control as SceneControl: return control.culled
  default: return table.contains(layer) && layer.isHidden
  }
}

@MainActor private func setCulled(_ layer: CALayer, _ culled: Bool) {
  switch layer.delegate {
  case let box as SceneBox: box.culled = culled
  case let control as SceneControl: control.culled = culled
  default: break
  }
  layer.isHidden = culled
}

@MainActor func cullRows(_ scroll: SceneScroll) {
  guard !sharing else { return }
  let (port, culled) = (scroll.bounds, culledLayers(scroll))
  let vertical =
    scroll.contentSize.height > port.height + 1 && scroll.contentSize.width <= port.width + 1
  let band = port.insetBy(dx: 0, dy: -margin)
  var kept = Set<ObjectIdentifier>()
  CATransaction.begin()
  CATransaction.setDisableActions(true)
  defer { CATransaction.commit() }
  func walk(_ layer: CALayer, _ depth: Int) {
    for child in layer.sublayers ?? [] {
      let view = child.delegate as? UIView
      guard view == nil || view is SceneBox || view is SceneControl else { continue }
      // Children are placed where a moving layer lands, so its whole subtree waits for the end.
      guard child.animationKeys() == nil else { continue }
      let frame = child.convert(child.bounds, to: scroll.layer)
      let wasCulled = isCulled(child, culled)
      if frame.maxY < band.minY || frame.minY > band.maxY {
        // A layer the scene hid stays hidden.
        guard wasCulled || !(view?.isHidden ?? child.isHidden) else { continue }
        if !wasCulled { setCulled(child, true) }
        culled.add(child)
        kept.insert(ObjectIdentifier(child))
      } else {
        // Another list may have culled a row the scene has since moved here.
        if wasCulled { setCulled(child, false) }
        if frame.height > band.height, depth < 4 { walk(child, depth + 1) }
      }
    }
  }
  if vertical { walk(scroll.layer, 0) }
  // Show everything this pass did not hide again: rows that came near, moved or left the list.
  for layer in culled.allObjects where !kept.contains(ObjectIdentifier(layer)) {
    if isCulled(layer, culled) { setCulled(layer, false) }
    culled.remove(layer)
  }
}

@MainActor private func showAll(_ scroll: SceneScroll) {
  let culled = culledLayers(scroll)
  CATransaction.begin()
  CATransaction.setDisableActions(true)
  for layer in culled.allObjects where isCulled(layer, culled) { setCulled(layer, false) }
  culled.removeAllObjects()
  CATransaction.commit()
}

// The scene moved, added or animated rows: decide again before this frame commits. A list
// that left the window shows its rows, which the scene may have moved into another list.
@MainActor func cullAfterApply(_ session: SessionView) {
  for scroll in cullingScrolls.allObjects where scroll.host === session {
    if scroll.window == nil { showAll(scroll) } else { scroll.setNeedsLayout() }
  }
}

// A shared picture renders the real layer tree, so lists under or around it show every row.
@MainActor func showCulledRows(_ view: UIView, _ shown: Bool) {
  sharing = shown
  for scroll in cullingScrolls.allObjects
  where scroll.isDescendant(of: view) || view.isDescendant(of: scroll) {
    if shown { showAll(scroll) } else { scroll.setNeedsLayout() }
  }
}
