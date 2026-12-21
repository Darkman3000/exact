import ExactAppModules
import ExactModules
import Foundation

struct Failure: Error {
  let message: String
}

// Only the task that cancel() queued can still own this tag after withValue returns.
final class Tag: Sendable {
  let done: AsyncStream<Void>.Continuation
  init(_ done: AsyncStream<Void>.Continuation) { self.done = done }
  deinit { done.finish() }
}

enum DuringCancel {
  @TaskLocal static var tag: Tag?
}

@MainActor
final class Scanner {
  let host = ExactSDKHost()
  let client = ExactModuleContext()
  var first: Task<String, Error>?
  var second: Task<String, Error>?
  var pending: [UInt64: ExactSDKReply<String>] = [:]
  var stopped: [UInt64] = []
  weak var queued: Tag?

  func scan(_ n: UInt64, beforeReturning: () -> Void = {}) async throws -> String {
    let call = CallContext(
      sessionId: 1, generation: 2, owner: 3, requestId: n,
      origin: .userGesture, userActivation: true, foreground: true)
    host.begin(call, live: { true })
    host.bind(client, call, grants: [])
    return try await client.withSDKResult(call, facility: "scan") { reply in
      pending[n] = reply
      beforeReturning()
      return { self.stopped.append(n) }
    }
  }

  func expectCancelled(_ request: Task<String, Error>, _ n: UInt64) async throws {
    do {
      _ = try await request.value
    } catch let refusal as ModuleCallError where refusal == .cancelled(requestId: n) {
      return
    }
    throw Failure(message: "A cancelled scan returned an answer")
  }

  func cancelFromAnotherThread() async throws {
    let call = Task<String, Error>.immediate { try await self.scan(1) }
    let late = pending[1]!
    await Task.detached {
      precondition(!Thread.isMainThread)
      call.cancel()
    }.value
    try await expectCancelled(call, 1)
    precondition(!late.send("Late page"))
    host.close()
    precondition(stopped == [1])
  }

  @inline(never)
  func queueCancellation(_ done: AsyncStream<Void>.Continuation) {
    let tag = Tag(done)
    queued = tag
    DuringCancel.$tag.withValue(tag) { first!.cancel() }
  }

  func reuseScanner() async throws {
    let (drained, done) = AsyncStream<Void>.makeStream()
    first = Task {
      try await self.scan(1) {
        self.queueCancellation(done)
        precondition(self.queued != nil, "The cancel task didn't inherit the tag")
        self.host.retire(1)
        self.second = Task<String, Error>.immediate { try await self.scan(2) }
        precondition(self.pending[2] != nil && self.queued != nil)
      }
    }
    try await expectCancelled(first!, 1)
    // Don't answer scan 2 until the queued cancellation task has finished.
    for await _ in drained { preconditionFailure("The tag only signals its release") }
    guard stopped == [1] else {
      throw Failure(message: "The first cancellation stopped the next scan")
    }
    precondition(!pending[1]!.send("Late page"))
    precondition(pending[2]!.send("Passport"))
    precondition(!pending[2]!.send("Duplicate"))
    let answer = try await second!.value
    precondition(answer == "Passport")
    host.close()
    precondition(stopped == [1])
  }
}

@main
struct Checks {
  @MainActor
  static func main() async {
    do {
      for _ in 0..<128 {
        try await Scanner().cancelFromAnotherThread()
        try await Scanner().reuseScanner()
      }
      print("PASS · 128 off-thread cancellations and 128 late cancellations")
    } catch let failure as Failure {
      print("FAIL · " + failure.message)
      exit(1)
    } catch {
      print("FAIL · Unexpected SDK error", error)
      exit(2)
    }
  }
}
