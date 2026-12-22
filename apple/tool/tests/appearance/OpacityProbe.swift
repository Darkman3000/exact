extension Snapshot {
  func inert(_ id: UInt32) -> Bool { false }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
}
extension SessionView {
  func isNonInteractiveTextView(_ view: UIView) -> Bool { false }
}
func nativeSearchField(_ view: UIView?) -> Bool { false }
func applyTextAreaGate(_: SessionView, _: UIView, enabled: Bool, node: ExactSceneNode) {}

@main @MainActor
struct OpacityProbe {
  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 96, height: 24))
    host.backgroundColor = .white
    let scene = host.snapshot!
    let boxes: [UIView] = [SceneBox(), SceneBox(), SceneControl()]
    for (index, box) in boxes.enumerated() {
      let id = UInt32(index + 1)
      var node = ExactSceneNode()
      node.node = id
      node.x = Float(index * 32)
      node.width = 32
      node.height = 24
      scene.nodes[id] = node
      var paint = ExactScenePaint()
      paint.node = id
      paint.background_light = 0x0000_00ff
      paint.background_dark = paint.background_light
      if index == 1 {
        paint.top_left_x = 8
        paint.top_left_y = 8
        paint.bottom_right_x = 2
        paint.bottom_right_y = 2
      }
      scene.paints[id] = paint
      box.frame = node.frame
      host.views[id] = box
      host.addSubview(box)
      let child = UIView(frame: box.bounds.insetBy(dx: 10, dy: 6))
      child.backgroundColor = .white
      box.addSubview(child)
      host.style(id)
    }

    for alpha: Float in [0.5, 1, 0.25] {
      for id in host.views.keys {
        if alpha == 0.25 {
          var clip = ExactSceneClipRect()
          clip.width = 32
          clip.height = 24
          scene.clips[id] = clip
          host.style(id)
        }
        var effect = ExactSceneEffect()
        effect.opacity = alpha
        scene.effects[id] = effect
        host.applyNativeAppearance(id)
      }
      let context = CGContext(
        data: nil, width: 96, height: 24, bitsPerComponent: 8, bytesPerRow: 96,
        space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
      host.layer.render(in: context)
      let row = context.data!.assumingMemoryBound(to: UInt8.self) + 12 * 96
      let fills = boxes.indices.map { row[32 * $0 + 4] }
      let ink = boxes.indices.map { row[32 * $0 + 16] }
      precondition(fills.allSatisfy { abs(Float($0) - 255 * (1 - alpha)) <= 1 }, "fills \(fills)")
      precondition(ink == [255, 255, 255], "white children at \(alpha) opacity: \(ink)")
    }
  }
}
