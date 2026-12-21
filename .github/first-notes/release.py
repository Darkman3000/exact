"""Build the six screens with the normal Exact 2 iOS release command."""
import json
import os
import plistlib
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parent))
from notes import OUT, TEMP, CASES, create, inputs, prepare, record, run, sha
from product import pack, unpack


def inspect(d, app):
    info = plistlib.loads((app / "Info.plist").read_bytes())
    name = info["CFBundleExecutable"]
    assert name and name == Path(name).name
    assert info["ExactCommit"] == os.environ["ARM_REV"]
    assert info["ExactCommitDirty"] is False and info["ExactBuildKind"] == "release"
    assert not list(app.rglob("*.xctest"))
    run(d / "signature", ["codesign", "--verify", "--deep", "--strict", app])
    exe = app / name
    arch = run(d / "arch", ["lipo", "-archs", exe]).split()
    sdk = run(d / "sdk", ["xcrun", "vtool", "-show-build", exe])
    assert arch == [b"arm64"] and b"IOSSIMULATOR" in sdk
    receipt = json.loads((app / "receipt.json").read_bytes())
    return dict(id=info["CFBundleIdentifier"], name=name, file=app.name, exe=sha(app / name),
                product=info["ExactCommit"], receipt=receipt)


def release(case):
    d = prepare(*case)
    fixture = inputs()
    args = "bun exact.mjs ios --no-install --release --rebuild --json".split()
    result = json.loads(run(d / "release", args))
    assert (result["target"], result["trust"], result["signing"]) == ("ios-simulator", "production", "ad-hoc")
    assert "installed" not in result, result
    current = inputs()
    assert current == fixture, [name for name in fixture if current[name] != fixture[name]]
    app = Path(result["path"]).resolve(strict=True)
    assert app.suffix == ".app" and app.is_relative_to(Path(os.environ["EXACT_APPLE_OUTPUT"]).resolve())
    product = inspect(d, app)
    archive = d / "app.zip"
    members = pack(archive, app)
    with TemporaryDirectory(dir=TEMP) as tmp:
        copy = unpack(archive, Path(tmp)/"notes", members)
        run(d / "copy", ["codesign", "--verify", "--deep", "--strict", copy])
    record(d / "app.json", dict(case=d.name, archive=sha(archive), members=members, **product))


if __name__ == "__main__":
    create()
    for case in CASES:
        print(*case, flush=True)
        release(case)
