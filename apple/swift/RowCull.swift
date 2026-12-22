import UIKit

// Opt-in by `apple.cullRows` in app.json (expo/exact#8564, LLP 1172.002 E6). Core Animation
// walks every layer of a long list on every frame, so a vertical list hides the content that
// lies wholly outside its port and a margin. Only the render tree changes: a culled scene
// view still answers `isHidden == false`, so accessibility, focus and the scene's own reads
// still reach it, and VoiceOver scrolls it in like any other row. Hit testing reads the
// layer and skips it.
private let margin: CGFloat = 200
private var culledKey = 0
private let cullingScrolls = NSHashTable<UIScrollView>.weakObjects()

@MainActor private func culledLayers(_ scroll: UIScrollView) -> NSHashTable<CALayer> {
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
      let frame = child.convert(child.bounds, to: scroll.layer)
      // An animating layer stays until its animation ends; a layer hidden by the scene stays hidden.
      let wasCulled = isCulled(child, culled)
      if frame.maxY < band.minY || frame.minY > band.maxY, child.animationKeys() == nil,
        wasCulled || !(view?.isHidden ?? child.isHidden)
      {
        if !wasCulled { setCulled(child, true) }
        culled.add(child)
        kept.insert(ObjectIdentifier(child))
      } else if frame.height > band.height, depth < 4 {
        walk(child, depth + 1)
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

// The scene moved, added or animated rows: decide again before this frame commits.
@MainActor func cullAfterApply(_: SessionView) {
  for scroll in cullingScrolls.allObjects where scroll.window != nil { scroll.setNeedsLayout() }
}
