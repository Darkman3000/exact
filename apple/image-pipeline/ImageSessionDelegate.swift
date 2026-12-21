import Foundation

/// Session-owned `URLSessionDataDelegate` enforcing unified fail-closed redirect refusal
/// (`LLP 1172.000` E18) and a streaming 16 MiB body ceiling (`E15`) for Apple images (`LLP 1240.003` D1).
final class ImageSessionDelegate: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  private let lock = NSLock()
  private var buffers: [Int: Data] = [:]
  private var responses: [Int: HTTPURLResponse] = [:]
  private var refusals: [Int: Error] = [:]
  private typealias Completion = (Data?, HTTPURLResponse?, Error?) -> Void
  private var handlers: [Int: (headers: ((HTTPURLResponse) -> Void)?, done: Completion)] = [:]
  private let maxBytes: Int

  init(maxBytes: Int = 16 * 1024 * 1024) {
    self.maxBytes = maxBytes
  }

  func register(
    _ task: URLSessionDataTask, headers: ((HTTPURLResponse) -> Void)? = nil,
    done: @escaping (Data?, HTTPURLResponse?, Error?) -> Void
  ) {
    lock.lock()
    handlers[task.taskIdentifier] = (headers, done)
    buffers[task.taskIdentifier] = Data()
    lock.unlock()
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    lock.lock()
    refusals[task.taskIdentifier] = NSError(
      domain: "redirect-admission: image redirect refused", code: response.statusCode)
    lock.unlock()
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    lock.lock()
    let http = response as? HTTPURLResponse
    responses[dataTask.taskIdentifier] = http
    if response.expectedContentLength > 0 {
      buffers[dataTask.taskIdentifier]?.reserveCapacity(
        Int(min(response.expectedContentLength, 512 << 10)))
    }
    let headers = handlers[dataTask.taskIdentifier]?.headers
    lock.unlock()
    if let http { headers?(http) }
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let id = dataTask.taskIdentifier
    lock.lock()
    if refusals[id] != nil {
      lock.unlock()
      return
    }
    let next = (buffers[id]?.count ?? 0) + data.count
    if next > maxBytes {
      refusals[id] = NSError(
        domain: "body-ceiling: image response \(next) exceeds \(maxBytes)", code: 413)
      buffers.removeValue(forKey: id)
      lock.unlock()
      dataTask.cancel()
      return
    }
    buffers[id, default: Data()].append(data)
    lock.unlock()
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    let id = task.taskIdentifier
    lock.lock()
    let done = handlers.removeValue(forKey: id)?.done
    let buf = buffers.removeValue(forKey: id)
    let resp = responses.removeValue(forKey: id)
    let refusal = refusals.removeValue(forKey: id)
    if handlers.isEmpty {
      if buffers.capacity > 32 { buffers.removeAll() }
      if responses.capacity > 32 { responses.removeAll() }
      if refusals.capacity > 32 { refusals.removeAll() }
      if handlers.capacity > 32 { handlers.removeAll() }
    }
    lock.unlock()
    done?(refusal == nil && error == nil ? buf : nil, resp, refusal ?? error)
  }
}
