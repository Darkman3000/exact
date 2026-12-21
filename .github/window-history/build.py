"""Compile the Mac window policy from the two cited revisions and the release."""

from hashlib import sha256
from pathlib import Path
import plistlib
import subprocess

revisions = [
    "7fdeb616b6670b0822ca693bec2df2beaed8c82e",
    "7702c0266a1dadba45006211e36b505b6d0f128a",
    "83a3c4f89a4629112ce03d86db538dfdd53f6eab",
]


def read(path):
    """Compile once only if the inputs are byte-identical at every revision."""
    path = "host/apple/Sources/" + path + ".swift"
    inputs = [subprocess.check_output(["git", "show", f"{rev}:{path}"]) for rev in revisions]
    if any(data != inputs[0] for data in inputs):
        raise RuntimeError(path)
    print(sha256(inputs[0]).hexdigest(), path)
    return inputs[0].decode()


def block(source, start, end):
    a = source.index(start)
    b = source.index(end, a + len(start))
    return source[a:b]


def line(source, start):
    return block(source, start, "\n")


print(*revisions, sep="\n")
main = read("ExactMac/main")
mac = "ExactKit/Mac/"
docs = read(mac + "DocumentsMac")
launch = read(mac + "NoWindowLaunchMac")
window = read(mac + "SessionWindowMac")
link = read("ExactKit/AgentLink")
if main.count("setActivationPolicy(") != 1:
    raise RuntimeError("Inspect additional policy changes")
if main.count("ExactDocuments.windowSizes(") != 1:
    raise RuntimeError("Inspect additional sizing paths")
metadata = {
    "CFBundleIdentifier": "org.example.FrameCheck",
    "CFBundleVersion": "1",
    "CFBundleName": "FrameCheck",
    "CFBundleExecutable": "FrameCheck",
    "CFBundlePackageType": "APPL",
    "LSUIElement": True,
    "ExactWindow": {
        "width": 1140, "height": 720,
        "minWidth": 820, "minHeight": 540,
        "keepRunning": True,
    },
}
contents = Path("FrameCheck.app/Contents")
(contents / "MacOS").mkdir(exist_ok=True, parents=True)
(contents / "Info.plist").write_bytes(plistlib.dumps(metadata))

# The test has no app session, message handling, route content or pending animation.
# The window type, sizing, saved frames and activation call come from the checkout.
parts = [
    """
import AppKit

public enum ExactEnv {
    public static let agentCarried = false
    public static let agentMode = false
    public static let smoke = false
    public static let appName = "FrameCheck"
    public static let appMetadata = Bundle.main.infoDictionary!
    public static let environment: [String: String] = [:]
}

extension NSWindow {
    func deferSessionResize(_ frame: NSRect, display: Bool, animate: Bool) -> Bool {
        return false
    }
}
public enum LaunchKind {
""",
    block(launch, "    public static var accessory:", "\n    ///"),
    "}",
    "public enum ExactDocuments {",
    block(docs, "    public static var launchMode:", "\n    /// Whether the app ends"),
    block(docs, "    public static func keepsWindow(", "\n    ///"),
    "    @MainActor",
    block(docs, "    public static func furnish(", "\n    ///"),
    "}",
    line(link, "public typealias ExactDrivenWindow = ExactSessionWindow"),
    block(window, "open class ExactSessionWindow:", "\n/// Float"),
    line(main, "let app = NSApplication.shared"),
    line(main, "let agentMode ="),
    line(main, "let smoke ="),
    line(main, "let scripted ="),
    line(main, "app.setActivationPolicy("),
    line(main, "let (size, minimumSize, pageMinimumWidth)"),
    """
app.finishLaunching()
let reread = CommandLine.arguments.contains("reopen")
func dims(_ s: NSSize) -> String { "\\(Int(s.width))x\\(Int(s.height))" }
@MainActor func report(_ name: String, _ win: NSWindow? = nil) {
    let mode = app.activationPolicy() == .accessory ? "accessory" : "other"
    var text = name + " " + mode
    if let win {
        text += " content=" + dims(win.contentLayoutRect.size)
        text += " min=" + dims(win.contentMinSize)
        text += " visible=" + String(win.isVisible)
    }
    print(text)
    fflush(stdout)
    RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.35))
}
@MainActor func open(_ named: String) -> NSWindow {
    let window: NSWindow
""",
    line(main, "let rect = NSRect(origin: .zero, size: size)"),
    line(main, "window = ExactDocumentWindow(contentRect: rect"),
    "ExactDocuments.furnish(window)",
    line(main, "window.isRestorable = false"),
    line(main, "window.isReleasedWhenClosed = false"),
    block(main, "if minimumSize.width > 0", "\n        // A new window"),
    "let panel = false",
    "let w = (window: window, name: named)",
    block(main, 'if named == "settings" && !panel {', "\n    let size ="),
    """
    window.title = "FrameCheck " + named
    report(named + " creation", window)
    if named == "settings" {
        let frame = NSWindow.namedFrameAutosaveName(
            bundleID: Bundle.main.bundleIdentifier, named: named,
            scripted: scripted, pinnedDisplay: false)
        let placed = window.prepareNamedFrameAutosave(frame, restoring: false)
        print("frame read", placed)
        if let frame { window.setFrameAutosaveName(frame) }
    }
    window.makeKeyAndOrderFront(nil)
    return window
}
MainActor.assumeIsolated {
    print(reread ? "SECOND PROCESS" : "FRESH PROFILE")
    report("launch")
    let primary = open("main")
    report("main open", primary)
    let settings = open("settings")
    report("settings open", settings)
    if !reread {
        settings.setContentSize(NSSize(width: 920, height: 594))
        report("user resize", settings)
    }
    settings.close()
    report("settings closed", settings)
    if ExactDocuments.keepsWindow(main: true, placesStatusItems: true) {
        primary.orderOut(nil)
        report("main hidden", primary)
    }
    UserDefaults.standard.synchronize()
}
""",
]
source = "\n".join(parts)
Path("main.swift").write_text(source)
print(sha256(source.encode()).hexdigest(), "main.swift")
