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


def sim(*args):
    return subprocess.check_output([*SIM, *args], timeout=240).decode().strip()


def angle(phone, helper):
    lines = sim("spawn", phone, helper, "angle").splitlines()
    value, = [float(s) for s in lines if re.fullmatch(r"-?[0-9]+(?:[.][0-9]+)?", s)]
    assert 0 <= value <= 180, value
    return value


def closed_panel(phone, helper, out):
    before = angle(phone, helper)
    if before >= 1:
        sim("spawn", phone, helper, "fold", "0")
    sim("spawn", phone, helper, "orient", "portrait")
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


def install(phone, bundle, app, out):
    read("codesign", "--verify", "--strict", app)
    logged(out / "install.log", *SIM, "install", phone, app, timeout=300)
    disk = Path(sim("get_app_container", phone, bundle, "app"))
    read("codesign", "--verify", "--strict", disk)
    expected, actual = tree(app), tree(disk)
    write(out / "installed.json", dict(bundle=bundle, phone=phone, expected=expected, actual=actual))
    assert expected == actual


def visit(phone, app, facts, helper, common, out, seen):
    flags = closed_panel(phone, helper, out)
    write(out / "app.json", facts)
    bundle = facts["built"]["id"]
    assert bundle != GAUGE_ID
    install(phone, bundle, app, out)
    data = Path(sim("get_app_container", phone, bundle, "data")).resolve(strict=True)
    write(out / "container.json", str(data))
    assert data not in seen, "reused a note store"
    seen.add(data)
    runner = ["env", f"TEST_RUNNER_NOTES_CASE={facts['case']}",
              f"TEST_RUNNER_NOTES_BUNDLE={facts['built']['id']}", *common]
    try:
        with record(phone, flags, out):
            test(phone, runner, out)
    finally:
        end = angle(phone, helper)
        write(out / "finish.json", dict(degrees=end))
        assert end < 1, end
    logged(out / "uninstall.log", *SIM, "uninstall", phone, bundle, timeout=300)


def schedule(first, second, cases):
    suite = []
    for i, case in enumerate(cases):
        arm = second if i % 2 else first
        suite.append((f"{arm}-{case}", arm, case))
    # Retest the other phone's first app at the end to detect OS state left
    # by an earlier window on this phone.
    suite.append((f"repeat-{second}-{cases[0]}", second, cases[0]))
    return suite


def group(out, first, second, pins, releases, os_id, used, template, helper, gauge, common):
    suite = schedule(first, second, pins["cases"])
    write(out / f"{first}-first.json", suite)
    seen = set()
    errors = {}
    for attempt in (1, 2):
        dest = out / f"{first}-first-{attempt}"
        folder = None
        try:
            with fresh_phone(dest, os_id, used, template) as phone:
                install(phone, GAUGE_ID, gauge, dest)
                while suite:
                    name, arm, case = suite[0]
                    print(dest.name, name, flush=True)
                    folder = dest / name
                    folder.mkdir()
                    with releases(arm) as source, source.app(tuple(case.split("-"))) as (app, facts):
                        visit(phone, app, facts, helper, common, folder, seen)
                    suite.pop(0)
        except Exception:
            trace = traceback.format_exc()
            print(trace, flush=True)
            errors[dest.name] = dict(trace=trace, visit=folder.name if folder else None,
                                    in_test=test_failed(folder))
            write(out / (dest.name + "-error.json"), errors[dest.name])
            if not suite:
                return dict(errors=errors, remaining=[], cleanup_failed=True)
        else:
            break
    return dict(errors=errors, remaining=suite, cleanup_failed=False)


def test_failed(folder):
    if folder is None:
        return False
    step = folder / "tests.step.json"
    return step.exists() and json.loads(step.read_bytes())["exit"] != 0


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
    groups = {}
    a, b = pins["arms"]
    with fresh_phone(out / "clean", os_id, used) as template:
        logged(out / "stop.log", *SIM, "shutdown", template, timeout=300)
        for first, second in [(a, b), (b, a)]:
            groups[first] = group(out, first, second, pins, releases, os_id, used, template, helper, gauge, common)
    write(out / "visits.json", groups)
    failed = [key for key, run in groups.items() if run["remaining"] or run["cleanup_failed"]
              or any(e["in_test"] for e in run["errors"].values())]
    if failed:
        raise SystemExit(", ".join(failed))


if __name__ == "__main__":
    main()
