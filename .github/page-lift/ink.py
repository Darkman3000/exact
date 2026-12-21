"""Run the upstream UIKit test with a green button next to the link."""
from pathlib import Path
import subprocess as sp
import shutil
from build import TEMP
from check import CTL, RESULTS, iphone, run, write
import check
from watch import require, sha

def digest(path):
    return sha(path.read_bytes())

out = RESULTS / "ink"
out.mkdir()
check.RESULTS = out
folder = TEMP / "pixels"
folder.mkdir()
test = folder / "test.rs"
patch = Path(__file__).with_name("button-check.diff")
shutil.copy2("apple/tool/tests/native_bar_identifiers.rs", test)
require(digest(test) == "f825ec780a6dcbf225987cf6abb173daff1d020aa700ffdf9442bedafb2f9ca5", "Wrong original")
sp.check_call(["patch", "-p1", "-i", str(patch)], cwd=folder)
require(digest(test) == "4a280420e054af3ae49007dee74207eccdb1485553b82b0ad474b3f6de192df6", "Wrong assertion")
fixture = folder / "LinkFixture.swift"
fixture.write_text(test.read_text().split("fn link_menu() -> Probe {", 1)[1].split('r#"', 1)[1].split('"#', 1)[0])
original = Path("apple/swift/RowPreview.swift")
swift = original.read_text()
marker = "    layer.frame = row.bounds\n"
require(swift.count(marker) == 1, "Wrong row")
behind = folder / original.name
behind.write_text(swift.replace(marker, marker + "    layer.zPosition = CGFloat((-Float(UInt32.max)).nextDown)\n"))
sources = [Path("apple/swift") / (name + ".swift") for name in (
    "BarMenu", "BarSelection", "ButtonMenu", "LinkPreview", "LinkMenu")]
hashes = {str(p): digest(p) for p in [patch, test, fixture, behind, original, *sources]}
sdk = sp.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
for label, source in [("original", original), ("behind", behind)]:
    binary = folder / label
    run("xcrun", "swiftc", "-parse-as-library", "-whole-module-optimization", "-swift-version", "5",
        "-sdk", sdk, "-target", "arm64-apple-ios17.0-simulator", "-D", "FIELD",
        *sources, source, fixture, "-o", binary)
    hashes[str(binary)] = digest(binary)
write(out / "built.json", hashes)
answers = []
with iphone("button", "27.1", "iPhone-Duo") as device:
    for label in ("original", "behind"):
        failure = "the fill covered the button beside the link"
        for depth in ("nearby", "minimum"):
            result = sp.run([*CTL, "spawn", device, folder / label, depth],
                            capture_output=True, text=True, timeout=60, check=False)
            log = result.stdout + result.stderr
            ok = (result.returncode == 2 and failure in log if label == "original"
                  else result.returncode == 0 and "Link menu passed" in log)
            answers.append(dict(variant=label, depth=depth, exit=result.returncode, log=log, ok=ok))
            write(out / "answers.json", answers)
require(len(answers) == 4 and all(a["ok"] for a in answers), "Unexpected pixels")
