import CoreGraphics

func revealOffset(
  _ current: CGFloat, _ size: CGFloat,
  low: CGFloat = 0, high: CGFloat = 0, trailingCredit: CGFloat = 0,
  _ start: CGFloat, _ end: CGFloat,
  _ minEdge: CGFloat, _ maxEdge: CGFloat, _ alignment: UInt32
) -> CGFloat? {
  let port = max(0, size - low - high - trailingCredit)
  let spare = max(0, port - (maxEdge - minEdge))
  let scale = start + end > spare ? spare / (start + end) : 1
  let lo = minEdge - start * scale - low
  let hi = maxEdge + end * scale - low
  switch alignment {
  case 0: return lo
  case 1: return (lo + hi - port) / 2
  case 2: return hi - port
  default:
    // Leave this axis alone when the target fits inside or spans the viewport.
    let before = lo < current
    let after = hi > current + port
    if before == after { return nil }
    return before == (hi - lo <= port) ? lo : hi - port
  }
}
