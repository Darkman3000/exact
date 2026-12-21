import AppKit

let url = URL(fileURLWithPath: CommandLine.arguments[1]) as CFURL
let source = CGImageSourceCreateWithURL(url, nil)!
let image = CGImageSourceCreateImageAtIndex(source, 0, nil)!
let w = image.width, h = image.height
var pixels = [UInt8](repeating: 0, count: w * h * 4)
pixels.withUnsafeMutableBytes { bytes in
  let context = CGContext(
    data: bytes.baseAddress, width: w, height: h, bitsPerComponent: 8,
    bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
  context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
}

var blue: [[Int]] = [], orange: [[Int]] = []
func mark(_ runs: inout [[Int]], _ y: Int) {
  if runs.last?[1] != y { runs.append([y, y]) }
  runs[runs.count - 1][1] = y + 1
}

for y in 0..<h {
  var blues = 0, oranges = 0
  for col in 0..<32 {
    let x = (col * 2 + 1) * w / 64
    let i = (y * w + x) * 4
    let r = pixels[i], g = pixels[i + 1], b = pixels[i + 2]
    if b > 190 && r < 90 && g < 170 { blues += 1 }
    if r > 220 && (125...195).contains(g) && b < 40 { oranges += 1 }
  }
  if blues >= 23 { mark(&blue, y) }
  if oranges >= 23 { mark(&orange, y) }
}
let row: [String: Any] = ["size": [w, h], "blue": blue, "orange": orange]
print(String(data: try JSONSerialization.data(withJSONObject: row), encoding: .utf8)!)
