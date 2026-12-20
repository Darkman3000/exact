import Compression
import CryptoKit
import Foundation

// Each sample can replace a band of full-width BGRA scanlines.
// The hash covers the resulting whole display, including unchanged rows.
struct Band: Encodable {
  let first: Int
  let rows: Int
  let offset: Int
  let size: Int
  let wholeFrame: String
}

final class Pixels {
  let width: Int, height: Int
  private let file: FileHandle
  private let screen: UnsafeMutablePointer<UInt8>
  private let packed: UnsafeMutablePointer<UInt8>
  private var initial = true
  private var digest = ""
  private var offset = 0
  private var row: Int { width * 4 }

  init(_ file: FileHandle, _ width: Int, _ height: Int) throws {
    try require((1...4096).contains(width) && (1...4096).contains(height), "unexpected display size")
    self.file = file
    self.width = width
    self.height = height
    let count = 4 * width * height
    screen = .allocate(capacity: count)
    screen.initialize(repeating: 0, count: count)
    packed = .allocate(capacity: count)
  }

  deinit {
    screen.deallocate()
    packed.deallocate()
  }

  func accept(_ pixels: UnsafeRawBufferPointer, stride: Int) throws -> Band {
    try require(stride >= row && pixels.count / height >= stride, "short image")
    guard let data = pixels.baseAddress else { throw Failure(message: "no pixels") }
    var first = height, end = 0
    for y in 0..<height {
      let src = data + y * stride
      let dest = screen + y * row
      if initial || memcmp(dest, src, row) != 0 {
        memcpy(dest, src, row)
        first = min(first, y)
        end = y + 1
      }
    }
    if end == 0 { return Band(first: 0, rows: 0, offset: offset, size: 0, wholeFrame: digest) }
    initial = false
    var sha = SHA256()
    sha.update(bufferPointer: UnsafeRawBufferPointer(start: screen, count: height * row))
    digest = Data(sha.finalize()).base64EncodedString()

    let lines = end - first, bytes = lines * row
    let raw = screen + first * row
    let size = compression_encode_buffer(packed, bytes, raw, bytes, nil, COMPRESSION_LZ4_RAW)
    let compressed = size > 0 && size < bytes
    let n = compressed ? size : bytes
    try require(offset + n <= 256 * 1024 * 1024, "film exceeds limit")
    try file.write(contentsOf: Data(bytes: compressed ? packed : raw, count: n))
    defer { offset += n }
    return Band(first: first, rows: lines, offset: offset, size: n, wholeFrame: digest)
  }
}
