import UIKit

@MainActor
func linkPreviewTarget(_ view: UIView, inWindow: Bool = false) -> UIDragPreviewTarget? {
  guard !view.bounds.isEmpty, !view.isHidden, let window = view.window,
    var container = inWindow ? window : view.superview
  else { return nil }
  // Stay inside the page unless the preview must clear the page’s own paint.
  // UIKit can ask again after scrolling, so convert the live center and axes.
  while !(container.next is UIViewController), let next = container.superview {
    if next === window { break }
    container = next
  }
  let middle = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
  let center = view.convert(middle, to: container)
  let x = view.convert(CGPoint(x: middle.x + 1, y: middle.y), to: container)
  let y = view.convert(CGPoint(x: middle.x, y: middle.y + 1), to: container)
  let transform = CGAffineTransform(
    a: x.x - center.x, b: x.y - center.y, c: y.x - center.x, d: y.y - center.y, tx: 0, ty: 0)
  let determinant = transform.a * transform.d - transform.b * transform.c
  guard determinant.isFinite, determinant != 0 else { return nil }
  return UIDragPreviewTarget(container: container, center: center, transform: transform)
}
