"""PressCost from #3648. Each open follows a real link from the app's first page."""
import gzip, json, shutil, stat, struct, traceback, uuid
from pathlib import Path
from visit import HERE, PHONE, SIM, devices, fresh_phone, logged, read, record, sha, tree, unpack_sealed, write

ID = "org.example.presscost"


def signed(pins):
    source = HERE / "release"
    assert tree(source) == pins["contents"]
    for file in ("recipe", "signer", "product"):
        assert (source / file).read_text().split() == pins[file]
    app = unpack_sealed(source / "seven-routes", HERE / "signed", ID)
    assert app.name == "PressCost.app"
    read("codesign", "--verify", "--strict", app)
    return app


def runtime(out):
    choices = json.loads(read(*SIM, "list", "runtimes", "-j"))["runtimes"]
    write(out / "runtimes.json", choices)
    match, = [r for r in choices if r["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")
              and r["isAvailable"] and (r["version"], r["buildversion"]) == ("26.5", "23F77")
              and "arm64" in r["supportedArchitectures"]
              and PHONE in [p["identifier"] for p in r["supportedDeviceTypes"]]]
    return match["identifier"]


def recorders(out):
    stock = HERE / "feel.m"
    code = stock.read_text()
    for old, new in json.loads((HERE / "sample-calls.json").read_text()):
        assert code.count(old) == 1
        code = code.replace(old, new)
    calls = HERE / "calls.m"
    with calls.open("x") as f:
        f.write(code)

    made = {}
    for source in (stock, calls):
        lib = source.with_suffix(".dylib")
        logged(out / (source.stem + ".log"), "xcrun", "-sdk", "iphonesimulator", "clang",
               "-dynamiclib", "-fobjc-arc", "-O2", "-Wall", "-target", "arm64-apple-ios17.0-simulator",
               "-framework", "UIKit", "-framework", "QuartzCore", "-framework", "CoreGraphics",
               "-framework", "Foundation", "-framework", "IOSurface", source, HERE / "render.m",
               "-o", lib, "-install_name", "@rpath/feel.dylib", timeout=120)
        made[source.name] = dict(input=sha(source), binary=sha(lib), uuid=read("dwarfdump", "--uuid", lib))
    write(out / "recorders.json", made)


def collect(out, folder, mode, routes):
    missing = []
    for route in routes:
        for kind in ("jsonl", "samples"):
            file = folder / (route + "." + kind)
            if mode == "plain" or (kind == "samples" and mode != "calls"):
                assert not file.exists()
                continue
            if not file.exists():
                missing.append(file.name)
                continue
            assert stat.S_ISREG(file.lstat().st_mode)
            data = file.read_bytes()
            if kind == "samples":
                magic, size, text, n = struct.unpack_from("<4I", data)
                assert magic == 0x31525250 and size == 600 and text > 0
                assert len(data) == 16 + 32768 * size
                if not 0 < n <= 32768:
                    missing.append(f"{file.name}: sampler wrote {n} records")
                data = data[:16+n*size]
            with gzip.open(out / (file.name + ".gz"), "xb") as dest:
                dest.write(data)
    write(out / "missing.json", missing)
    return missing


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
    env = dict(RECEIPT_FOLDER=str(logs), PRESS_ROUTES=" ".join(routes), PRESS_MODE=mode)
    if mode != "plain":
        env["PRESS_RECORDER"] = str(HERE / ("calls.dylib" if mode == "calls" else "feel.dylib"))
    try:
        with record(udid, out):
            logged(out / "tests.log", "env", *[f"TEST_RUNNER_{k}={v}" for k, v in env.items()],
                   *common, "-destination", "id=" + udid, "-resultBundlePath", result,
                   "test-without-building", timeout=1500)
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
    assert set(plan["runs"]) <= {"plain", "frames", "stock", "calls"}
    for routes in plan["runs"].values():
        assert len(routes) == len(set(routes)) > 0
        assert set(routes) <= {"page-0", "page-100", "page-300", "page-600", "sheet-0", "sheet-100", "sheet-300"}
    write(out / "plan.json", dict(press=plan, tip=read("git", "log", "-1", "--format=%H %T"),
          sources={p.name:sha(p) for p in HERE.iterdir() if p.is_file()}, free=shutil.disk_usage(HERE).free,
          xcode=read("xcodebuild", "-version"), os=read("sw_vers"), arch=read("uname", "-m")))
    shutil.copyfile(HERE / "Observe.swift", out / "Formatted.swift")
    app = signed(plan["pins"])
    rid = runtime(out)
    recorders(out)

    common = ["xcodebuild", "-project", HERE / "Observe.xcodeproj", "-scheme", "Observe",
              "-derivedDataPath", HERE / "tests", "-jobs", "1", "-parallel-testing-enabled", "NO",
              "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO"]
    logged(out / "compile.log", *common, "-destination", "generic/platform=iOS Simulator",
           "build-for-testing", timeout=300)
    used = {uuid.UUID(d["udid"]) for group in devices().values() for d in group}
    failures = {}
    with fresh_phone(out / "template", rid, used) as template:
        logged(out / "shutdown.log", *SIM, "shutdown", template, timeout=300)
        for mode, routes in plan["runs"].items():
            print(mode, *routes, flush=True)
            try:
                with fresh_phone(out / mode, rid, used, template) as udid:
                    press(udid, app, routes, mode, common, out / mode)
            except Exception:
                failures[mode] = traceback.format_exc()
                print(failures[mode], flush=True)
    write(out / "failures.json", failures)
    assert not failures, list(failures)


if __name__ == "__main__":
    main()
