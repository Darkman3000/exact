"""PressCost from #3648. Each open follows a real link from the app's first page."""
import gzip, json, math, os, shutil, stat, struct, traceback, uuid
from pathlib import Path
from native import ID, open_build
from visit import HERE, PHONE, SIM, devices, fresh_phone, logged, read, record, sha, tree, write


def runtime(out):
    choices = json.loads(read(*SIM, "list", "runtimes", "-j"))["runtimes"]
    write(out / "runtimes.json", choices)
    match, = [r for r in choices if r["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")
              and r["isAvailable"] and (r["version"], r["buildversion"]) == ("26.5", "23F77")
              and "arm64" in r["supportedArchitectures"]
              and PHONE in [p["identifier"] for p in r["supportedDeviceTypes"]]]
    return match["identifier"]


LINKS = ["page-0", "page-100", "page-300", "page-600", "sheet-0", "sheet-100", "sheet-300"]
EVENT = struct.Struct("<2I7d")


def visits(routes):
    return ["-only-testing:Observe/Observe/test" + link.title().replace("-", "") for link in routes]


def recorder(out, name):
    source = HERE / (name + ".m")
    lib = source.with_suffix(".dylib")
    logged(out / "recorder.log", "xcrun", "-sdk", "iphonesimulator", "clang",
           "-dynamiclib", "-fobjc-arc", "-O2", "-Wall", "-Werror", "-target", "arm64-apple-ios17.0-simulator",
           "-framework", "UIKit", "-framework", "QuartzCore", "-framework", "Foundation", source,
           "-o", lib, "-install_name", "@rpath/" + lib.name, timeout=120)
    write(out / "recorder.json", dict(binary=sha(lib), uuid=read("dwarfdump", "--uuid", lib)))


def clock(raw, mode, route):
    assert len(raw) == 16 + EVENT.size * 8192, "truncated trace"
    magic, size, count, index = struct.unpack_from("<4I", raw)
    assert (magic, size, index) == (0x31504D54, EVENT.size, LINKS.index(route)), "header"
    assert 0 < count <= 8192, f"{count} events"
    used = raw[:16+size*count]
    assert not any(raw[len(used):]), "uncounted events"
    seen = []
    for kind, main, start, end, cpu, *values in EVENT.iter_unpack(used[16:]):
        assert all(map(math.isfinite, [start, end, cpu, *values])), "invalid reading"
        assert 0 < start <= end and cpu >= 0 and main == 1, "thread or clock"
        seen.append(kind)
    allowed = {1}
    assert 1 in seen, "no finger lift"
    if mode != "touch":
        allowed.add(5)
        assert seen.count(5) == 1, "missing or duplicate clock"
    if mode == "calibration":
        allowed |= {6, 7}
        assert seen.count(6) == seen.count(7) == 1, "missing pulse or pause"
    if mode == "phases":
        allowed |= {2, 3, 4}
        assert (4 if route.startswith("sheet") else 2) in seen, "missing navigation"
    assert set(seen) <= allowed, "unexpected event"
    return used


def collect(out, folder, mode, routes):
    failures = {}
    expected = {str(LINKS.index(route)): route for route in routes}
    found = {p.name for p in folder.iterdir()}
    for name in expected.keys() ^ found:
        failures[name] = "missing" if name in expected else "unexpected"
    for name in sorted(expected.keys() & found):
        file = folder / name
        info = file.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_size > 2_000_000:
            failures[name] = "wrong file type or size"
            continue
        raw = file.read_bytes()
        suffix = ".geometry.json.gz" if mode == "geometry" else ".clock.gz"
        try:
            if mode == "geometry":
                log = json.loads(raw)
                steps = {r["step"]: r["did"] for r in log["readings"]}
                wanted = ["jump", "land", "swiped", "layout", "next-jump", "end"]
                assert len(log["readings"]) == len(wanted) and list(steps) == wanted, "steps"
                for row in log["readings"]:
                    if row["step"] in ("swiped", "end"):
                        scroll, = row["long"]
                        assert not any(scroll[k] for k in ("dragging", "tracking", "decelerating")), row["step"]
                assert steps["jump"] == steps["next-jump"] == "jump", "could not find one long list"
            else:
                raw = clock(raw, mode, expected[name])
        except (ValueError, TypeError, KeyError, AssertionError) as error:
            failures[name] = repr(error)
        with gzip.open(out / (expected[name] + suffix), "xb") as dest:
            dest.write(raw)
    write(out / "invalid.json", failures)
    return failures


def press(udid, app, routes, mode, common, out):
    logged(out / "install.log", *SIM, "install", udid, app, timeout=180)
    installed = Path(read(*SIM, "get_app_container", udid, ID, "app")).resolve(strict=True)
    docs = Path(read(*SIM, "get_app_container", udid, ID, "data")).resolve(strict=True) / "Documents"
    assert docs.resolve(strict=True) == docs
    logs = docs / "opens"
    logs.mkdir()
    expected, actual = tree(app), tree(installed)
    write(out / "installed.json", dict(path=str(installed), expected=expected, actual=actual, logs=str(logs)))
    assert actual == expected

    result = HERE / (out.name + ".xcresult")
    geometry = mode == "geometry"
    lib = HERE / ("geometry.dylib" if geometry else "clock.dylib")
    env = dict(PRESS_LINKS=" ".join(LINKS), PRESS_MODE=mode, PRESS_RECORDER=str(lib))
    tests = visits(["z-" + r.split("-")[0] + "-end" for r in routes] if geometry else routes)
    run = [*common, "-destination", "id=" + udid, "test-without-building"]
    try:
        # Exercise XCTest once on this boot before asking it to launch the first app.
        logged(out / "runner.log", *run, *visits(["runner"]), timeout=240)
        with record(udid, out):
            logged(out / "tests.log", "env", *[f"TEST_RUNNER_{k}={v}" for k, v in env.items()],
                   *run, "-resultBundlePath", result, *tests, timeout=1800)
    finally:
        try:
            if result.exists():
                tool = ["xcrun", "xcresulttool"]
                logged(out / "attachments.log", *tool, "export", "attachments", "--path", result,
                       "--output-path", out / "pictures", timeout=120)
                for view in ("summary", "tests"):
                    data = read(*tool, "get", "test-results", view, "--path", result)
                    write(out / (view + ".json"), json.loads(data))
        finally:
            missing = collect(out, logs, mode, routes)
    assert result.exists() and not missing, missing


def main():
    out = HERE.parent / "first-opens"
    out.mkdir()
    plan = json.loads((HERE / "opens.json").read_text())
    write(out / "plan.json", dict(press=plan, tip=read("git", "log", "-1", "--format=%H %T"),
          sources={p.name:sha(p) for p in HERE.iterdir() if p.is_file()}, free=shutil.disk_usage(HERE).free,
          xcode=read("xcodebuild", "-version"), os=read("sw_vers"), arch=read("uname", "-m")))
    shutil.copyfile(HERE / "Observe.swift", out / "Formatted.swift")
    stage = os.environ["PRESS_STAGE"]
    apps = open_build(plan["packages"])
    rid = runtime(out)
    recorder(out, stage)

    common = ["xcodebuild", "-project", HERE / "Observe.xcodeproj", "-scheme", "Observe",
              "-derivedDataPath", HERE / "tests", "-jobs", "1", "-parallel-testing-enabled", "NO",
              "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO"]
    logged(out / "compile.log", *common, "-destination", "generic/platform=iOS Simulator",
           "build-for-testing", timeout=300)
    used = {uuid.UUID(d["udid"]) for group in devices().values() for d in group}
    failures = {}
    with fresh_phone(out / "template", rid, used) as template:
        logged(out / "shutdown.log", *SIM, "shutdown", template, timeout=300)
        for which, (app, selection) in plan[stage].items():
            routes = plan["routes"][selection]
            mode = "calibration" if which == "calibration" else stage
            folder = out / which
            print(which, app, *routes, flush=True)
            try:
                with fresh_phone(folder, rid, used, template) as udid:
                    press(udid, apps[app], routes, mode, common, folder)
            except Exception:
                failures[which] = traceback.format_exc()
                print(failures[which], flush=True)
    write(out / "failures.json", failures)
    assert not failures, list(failures)


if __name__ == "__main__":
    main()
