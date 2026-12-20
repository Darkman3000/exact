import UIKit

// Express the source axes in the destination, including any intervening scales.
@MainActor private func basis(_ from: UIView, _ to: UIView, _ origin: CGPoint) -> CGAffineTransform
{
  let p = from.convert(origin, to: to)
  let x = from.convert(CGPoint(x: origin.x + 1, y: origin.y), to: to)
  let y = from.convert(CGPoint(x: origin.x, y: origin.y + 1), to: to)
  return CGAffineTransform(
    a: x.x - p.x, b: x.y - p.y, c: y.x - p.x, d: y.y - p.y, tx: p.x, ty: p.y)
}

@MainActor func rowPreview(_ host: SessionView, _ link: LinkMenu, _ scene: Snapshot)
  -> UITargetedPreview?
{
  guard let linkView = link.view, !linkView.isHidden, !linkView.bounds.isEmpty,
    let id = UInt32(exactly: scene.parent(link.id)), let row = host.views[id],
    linkView.superview === row, let parent = UInt32(exactly: scene.parent(id)),
    let card = row.superview, let window = row.window, !row.bounds.isEmpty, !row.isHidden
  else { return nil }
  let site: ExactSceneSite? = scene.row(id, .site)
  let wrapper: ExactSceneSite? = scene.row(parent, .site)
  let swipe = (wrapper?.grouped_edges ?? 0) & 16 != 0
  let grouped = (site?.grouped_edges ?? 0) & 1 != 0
  guard grouped || swipe || scene.role(parent) == .list else { return nil }
  let middle = CGPoint(x: row.bounds.midX, y: row.bounds.midY)
  var axes = basis(row, window, middle)
  let center = CGPoint(x: axes.tx, y: axes.ty)
  axes.tx = 0
  axes.ty = 0
  let determinant = axes.a * axes.d - axes.b * axes.c
  guard determinant.isFinite, determinant != 0 else { return nil }
  let target = UIPreviewTarget(container: window, center: center, transform: axes)
  let parameters = UIPreviewParameters()
  parameters.backgroundColor = .clear
  if grouped || swipe, let owner = swipe ? card.superview : card,
    let mask = owner.layer.mask as? CAShapeLayer,
    let path = mask.path
  {
    let outline = UIBezierPath(cgPath: path)
    outline.apply(basis(owner, row, mask.frame.origin))
    let bounds = CGPath(rect: row.bounds, transform: nil)
    parameters.visiblePath = UIBezierPath(cgPath: outline.cgPath.intersection(bounds))
  }
  // UIKit briefly drops its platter clip. Give the live row the clipped paint
  // for this opening without moving either the view or its sibling layer.
  let preview = UITargetedPreview(view: row, parameters: parameters, target: target)
  (row.layer.sublayers?.first as? PreviewLayer)?.removeFromSuperlayer()
  if let paint = host.layers[id] {
    let fill = PreviewPaint(paint, row, parameters.visiblePath)
    let key = Unmanaged.passUnretained(preview).toOpaque()
    objc_setAssociatedObject(preview, key, fill, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  return preview
}

private final class PreviewLayer: CALayer {}

private final class PreviewPaint {
  let layer = PreviewLayer()

  @MainActor init(_ paint: CALayer, _ row: UIView, _ outline: UIBezierPath?) {
    layer.frame = row.bounds
    layer.contents =
      UIGraphicsImageRenderer(bounds: row.bounds).image { context in
        outline?.addClip()
        paint.render(in: context.cgContext)
      }.cgImage
    row.layer.insertSublayer(layer, at: 0)
  }

  deinit { layer.removeFromSuperlayer() }
}

extension SessionView {
  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
    dismissalPreviewForItemWithIdentifier identifier: NSCopying
  ) -> UITargetedPreview? {
    let preview = contextMenuInteraction(
      interaction, configuration: configuration,
      highlightPreviewForItemWithIdentifier: identifier)
    return preview?.view === interaction.view ? nil : preview
  }
}
