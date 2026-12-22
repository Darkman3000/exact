"""Start FirstNotes on the cover display and tap Add where it appears."""
import json
import re
import struct
import subprocess
import sys
import traceback
import uuid
from pathlib import Path

from visit import (
    GAUGE_ID, HERE, SIM, aim_at_inner_panel, devices, digest, fresh_phone, logged,
    read, record, runtime, sha, signed_hinge, test, tree, turn_app, write,
)


def angle(phone, helper):
    lines = read(*SIM, "spawn", phone, helper, "angle").splitlines()
    value, = [float(s) for s in lines if re.fullmatch(r"-?[0-9]+(?:[.][0-9]+)?", s)]
    assert 0 <= value <= 180, value
    return value


def closed_panel(phone, helper, out):
    before = angle(phone, helper)
    if before >= 1:
        read(*SIM, "spawn", phone, helper, "fold", "0")
    read(*SIM, "spawn", phone, helper, "orient", "portrait")
    current = angle(phone, helper)
    assert current < 1, current

    shot = out / "panel.png"
    cmd = [*SIM, "io", phone, "screenshot"]
    probe = subprocess.run([*cmd, shot], capture_output=True, text=True, timeout=120)
    flags = []
    if probe.returncode:
        displays = re.findall(r"(--display=\d+)\s+[^\n]*?\b(\d+)x(\d+)\b", probe.stderr)
        flag, = [name for name, w, h in displays if (w, h) == ("1398", "2034")]
        flags.append(flag)
        read(*cmd, *flags, shot)
    png = shot.read_bytes()
    assert png.startswith(b"\x89PNG\r\n\x1a\n") and png[12:16] == b"IHDR"
    assert struct.unpack_from(">II", png, 16) == (1398, 2034)
    write(out / "cover.json", dict(before=before, degrees=current, flags=flags, screens=probe.stderr))
    return flags


def visit(phone, app, facts, helper, gauge, common, out):
    flags = closed_panel(phone, helper, out)
    write(out / "app.json", facts)
    installed = {}
    for bundle, path, name in [(GAUGE_ID, gauge, "gauge"), (facts["built"]["id"], app, "app")]:
        read("codesign", "--verify", "--strict", path)
        logged(out / f"{name}-install.log", *SIM, "install", phone, path, timeout=300)
        disk = Path(read(*SIM, "get_app_container", phone, bundle, "app"))
        read("codesign", "--verify", "--strict", disk)
        installed[bundle] = [tree(path), tree(disk)]
        assert len(set(installed[bundle])) == 1
    write(out / "installed.json", installed)
    runner = ["env", f"TEST_RUNNER_NOTES_CASE={facts['case']}",
              f"TEST_RUNNER_NOTES_BUNDLE={facts['built']['id']}", *common]
    try:
        with record(phone, flags, out):
            test(phone, runner, out)
    finally:
        end = angle(phone, helper)
        write(out / "finish.json", dict(degrees=end))
        assert end < 1, end


def notes_in(pins):
    kit = HERE / "notes"
    assert tree(kit) == digest(pins["notes"])
    sys.path.insert(0, str(kit / "kit"))
    from audit import releases
    return releases


def main():
    pins = json.loads((HERE / "pins.json").read_text())
    releases = notes_in(pins)
    if sys.argv[1:] == ["--check-apps"]:
        for arm in pins["arms"]:
            with releases(arm) as source:
                for case in pins["cases"]:
                    with source.app(tuple(case.split("-"))) as (_, facts):
                        print(arm, facts["case"], facts["plan"])
        return

    out = HERE.parent / "add-results"
    out.mkdir()
    assert read("git", "show", "-s", "--format=%H %T").split() == pins["hinge"]
    helper = signed_hinge(out)
    swift = sorted(HERE.glob("*.swift"))
    write(out / "plan.json", dict(pins=pins, recipe=(HERE / "recipe").read_text().split(),
          helper=sha(helper), xcode=read("xcodebuild", "-version"), mac=read("sw_vers"),
          sources={p.name: sha(p) for p in HERE.iterdir() if p.suffix in {".py", ".swift"}}))
    logged(out / "format.log", "xcrun", "swift-format", "format", "-i", *swift, timeout=60)
    logged(out / "lint.log", "xcrun", "swift-format", "lint", "--strict", *swift, timeout=60)
    aim_at_inner_panel(out)  # Append the SDK's gesture synthesizer and display lookup.
    write(out / "formatted.json", {p.name: sha(p) for p in swift})
    gauge = turn_app()
    common = ["xcodebuild", "-project", HERE / "Observe.xcodeproj", "-scheme", "Observe",
              "-derivedDataPath", HERE / "tests", "-jobs", "1", "-parallel-testing-enabled", "NO",
              "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO"]
    logged(out / "compile.log", *common, "-destination", "generic/platform=iOS Simulator",
           "build-for-testing", timeout=300)

    used = {uuid.UUID(d["udid"]) for group in devices().values() for d in group}
    os_id = runtime(pins, out)
    failures = {}
    with fresh_phone(out / "clean", os_id, used) as template:
        logged(out / "stop.log", *SIM, "shutdown", template, timeout=300)
        for i, case in enumerate(pins["cases"]):
            for arm in (pins["arms"][::-1] if i % 2 else pins["arms"]):
                name = f"{arm}-{case}"
                folder = out / name
                print(name, flush=True)
                try:
                    with releases(arm) as source, source.app(tuple(case.split("-"))) as (app, facts):
                        with fresh_phone(folder, os_id, used, template) as phone:
                            visit(phone, app, facts, helper, gauge, common, folder)
                except Exception:
                    failures[name] = traceback.format_exc()
                    print(failures[name], flush=True)
                write(out / "failures.json", failures)
            if i == 0 and len(failures) == len(pins["arms"]):
                raise SystemExit("Neither first menu completed. See both visits before retrying.")
    if failures:
        raise SystemExit(", ".join(failures))


if __name__ == "__main__":
    main()
