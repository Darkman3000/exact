import AppKit
import CoreMedia
import ScreenCaptureKit

struct Draw: Encodable {
  let sequence: Int
  let ptsValue: Int64
  let timescale: Int32
  let displayTicks: UInt64?
  let receivedNS: UInt64
  let valid: Bool
  let ptsFlags: UInt32
  let discontinuity: Bool
  let status: Int
  let band: Band?
}

struct Source: Encodable {
  let onlyBundle: String
  let pid: pid_t
  let displayID: CGDirectDisplayID
  let filterRect: CGRect
  let pointsToPixels: Float
  let pixels: [Int]
  let timebase: [UInt32]
  let nominalHz: Int
}

private func newFile(_ dir: URL, _ name: String) throws -> FileHandle {
  let url = dir.appendingPathComponent(name)
  try Data().write(to: url, options: .withoutOverwriting)
  return try FileHandle(forWritingTo: url)
}

// Sample callbacks and the stop handler update the state on this queue.
final class Camera: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
  // SCStreamConfiguration does not retain its background color.
  private static let backdrop = CGColor(red: 0.04, green: 0.12, blue: 0.15, alpha: 1)
  private let queue = DispatchQueue(label: "Shelf.draw")
  private var failure: Error?
  private var count = 0
  private var sawImage = false
  private let log: FileHandle
  private let binary: FileHandle
  private let pixels: Pixels
  private let encoder = JSONEncoder()

  private init(folder: URL, width: Int, height: Int) throws {
    log = try newFile(folder, "draw.ndjson")
    binary = try newFile(folder, "bands.bin")
    pixels = try Pixels(binary, width, height)
    super.init()
  }

  func stream(_ stream: SCStream, didStopWithError error: Error) {
    queue.async { self.failure = self.failure ?? error }
  }

  private func save(_ buffer: CMSampleBuffer) throws {
    try require(count < 15_000, "too many samples")
    let now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
    let pts = CMSampleBufferGetPresentationTimeStamp(buffer)
    let records = CMSampleBufferGetSampleAttachmentsArray(
      buffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]]
    let info = records?.count == 1 ? records?.first : nil
    let status = info?[.status] as? Int ?? -1

    var band: Band?
    if status == SCFrameStatus.complete.rawValue {
      guard pts.isNumeric, buffer.isValid, let image = CMSampleBufferGetImageBuffer(buffer),
        CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
        CVPixelBufferGetWidth(image) == pixels.width && CVPixelBufferGetHeight(image) == pixels.height,
        CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
      else { throw Failure(message: "unexpected capture buffer") }
      defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
      guard let base = CVPixelBufferGetBaseAddress(image) else { throw Failure(message: "no frame") }
      let data = UnsafeRawBufferPointer(start: base, count: CVPixelBufferGetDataSize(image))
      band = try pixels.accept(data, stride: CVPixelBufferGetBytesPerRow(image))
      sawImage = true
    }

    let dropped = CMGetAttachment(
      buffer, key: kCMSampleBufferAttachmentKey_DroppedFrameReason, attachmentModeOut: nil) != nil
    let frame = Draw(
      sequence: count, ptsValue: pts.value, timescale: pts.timescale,
      displayTicks: (info?[.displayTime] as? NSNumber)?.uint64Value, receivedNS: now,
      valid: buffer.isValid, ptsFlags: pts.flags.rawValue,
      discontinuity: dropped, status: status, band: band)
    try log.write(contentsOf: encoder.encode(frame) + Data([10]))
    count += 1
  }

  func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
    guard failure == nil else { return }
    do {
      try require(type == .screen, "unrequested output")
      try save(buffer)
    } catch { failure = error }
  }

  private func awaitFirstImage() async throws {
    for _ in 0..<500 {
      let ready = try queue.sync {
        if let failure { throw failure }
        return sawImage
      }
      if ready { return }
      try await Task.sleep(for: .milliseconds(20))
    }
    throw Failure(message: "never got an image of the app")
  }

  @MainActor static func film<T>(
    _ app: NSRunningApplication, into folder: URL, visit: @MainActor () async throws -> T
  ) async throws -> T {
    try require(CGPreflightScreenCaptureAccess() && app.bundleIdentifier == "org.example.shelf", "cannot film Shelf")
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
    let shelf = try one(content.applications.filter { $0.processID == app.processIdentifier }, "Shelf process")
    try require(shelf.bundleIdentifier == app.bundleIdentifier, "capture found the wrong app")
    let screen = try one(NSScreen.screens, "screen")
    let display = try one(content.displays.filter { $0.displayID == CGMainDisplayID() }, "display")

    let filter = SCContentFilter(display: display, including: [shelf], exceptingWindows: [])
    filter.includeMenuBar = false
    let scale = screen.backingScaleFactor
    let options = SCStreamConfiguration()
    options.width = Int(screen.frame.width * scale)
    options.height = Int(screen.frame.height * scale)
    options.queueDepth = 6
    options.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    options.showsCursor = false
    options.pixelFormat = kCVPixelFormatType_32BGRA
    options.colorSpaceName = CGColorSpace.sRGB
    options.backgroundColor = backdrop
    options.ignoreShadowsDisplay = true
    options.capturesAudio = false

    var timebase = mach_timebase_info_data_t()
    try require(mach_timebase_info(&timebase) == KERN_SUCCESS, "no screen clock")
    try emit(Source(
      onlyBundle: shelf.bundleIdentifier, pid: shelf.processID, displayID: display.displayID,
      filterRect: filter.contentRect, pointsToPixels: filter.pointPixelScale,
      pixels: [options.width, options.height], timebase: [timebase.numer, timebase.denom],
      nominalHz: screen.maximumFramesPerSecond))
    let camera = try Camera(folder: folder, width: options.width, height: options.height)
    let stream = SCStream(filter: filter, configuration: options, delegate: camera)
    try stream.addStreamOutput(camera, type: .screen, sampleHandlerQueue: camera.queue)
    try await stream.startCapture()
    var result: Result<T, Error>
    do {
      try await camera.awaitFirstImage()
      result = .success(try await visit())
    } catch { result = .failure(error) }
    try await stream.stopCapture()
    try stream.removeStreamOutput(camera, type: .screen)
    try camera.queue.sync {
      if let failure = camera.failure { throw failure }
      try camera.log.close()
      try camera.binary.close()
      try emit(["capturedSamples": camera.count])
    }
    return try result.get()
  }
}
