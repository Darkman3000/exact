"""Open the issue's menu next to a button and compare the system table."""
import os
import plistlib
import shutil
import struct
import subprocess as sp
import time
import traceback
from pathlib import Path

from build import TEMP
from check import CTL, HERE, RESULTS, gestures, iphone, prepare_gestures, run, write
from paired import LAYERS, build, pack
from watch import fold_cover, hinge_tool, require, sha, verify_installed


def reference():
    bundle = TEMP / "Meals.app"
    bundle.mkdir()
    binary = bundle / "Meals"
    version = "27.1"
    sdk = sp.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
    run("xcrun", "swiftc", "-sdk", sdk, "-target", f"arm64-apple-ios{version}-simulator",
        "-O", "-whole-module-optimization", "-parse-as-library",
        "-module-name", "Meals", HERE / "Meals.swift", "-o", binary)
    scene = {"UISceneConfigurationName": "Rows", "UISceneDelegateClassName": "Meals.MealScene"}
    info = {
        "CFBundleIdentifier": "org.example.rows", "CFBundleName": "Meals",
        "CFBundleExecutable": "Meals", "CFBundlePackageType": "APPL",
        "CFBundleInfoDictionaryVersion": "6.0", "CFBundleVersion": "1",
        "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
        "MinimumOSVersion": version, "LSRequiresIPhoneOS": True,
        "UIDeviceFamily": [1], "UILaunchScreen": {},
        "UISupportedInterfaceOrientations": ["UIInterfaceOrientationPortrait"],
        "UIApplicationSceneManifest": {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {"UIWindowSceneSessionRoleApplication": [scene]},
        },
    }
    (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
    run("codesign", "--force", "--sign", "-", bundle)
    run("codesign", "--verify", "--strict", bundle)
    inventory = {str(p.relative_to(bundle)): sha(p.read_bytes()) for p in bundle.rglob("*") if p.is_file()}
    write(RESULTS / "table.json", inventory)
    return bundle


def clock():
    return time.monotonic_ns(), time.time_ns()


def size(png):
    require(png.startswith(b'\x89PNG\r\n\x1a\n\0\0\0\rIHDR'), "Missing screen")
    return struct.unpack(">II", png[16:24])


def trial(device, flags, bounds, app, dest, variant, cases):
    app_id = "org.example.rows"
    def container(kind):
        return Path(sp.check_output([*CTL, "get_app_container", device, app_id, kind], text=True).strip())

    def executable():
        return verify_installed(device, app, app_id)["Meals"]

    expected = sha((app/"Meals").read_bytes())
    dest.mkdir()
    run(*CTL, "install", device, app)
    try:
        require(executable() == expected, "Wrong installed binary")
        tmp = container("data")/"tmp"
        trace = tmp/"row-layers.tsv"
        require(not trace.exists(), "Stale trace")
        env = os.environ.copy()
        env.pop("TEST_RUNNER_ROW_PROBE", None)
        env["TEST_RUNNER_MEAL_CONTRAST"] = "1" if variant == "contrast" else "0"
        probe = None
        if variant == "layers":
            tmp.mkdir(exist_ok=True)
            path = tmp/LAYERS.name
            shutil.copy2(LAYERS, path)
            probe = sha(path.read_bytes())
            require(probe == sha(LAYERS.read_bytes()), "Wrong probe")
            env["TEST_RUNNER_ROW_PROBE"] = str(path)
        write(dest/"visit.json", dict(executable=expected, probe=probe, screen=bounds,
                                     variant=variant, tests=cases, started=clock()))
        try:
            gestures(device, flags, folder=dest, only=cases, film=variant != "layers",
                     drive=lambda *a, **kw: run(*a, **kw, env=env, timeout=600))
        finally:
            receipt = dict(executable_after=executable(), observer_present=trace.exists())
            if trace.exists():
                receipt.update(pack(trace, dest/"layers.tsv.gz"))
                last, valid, ticks = "", True, 0
                with trace.open() as rows:
                    for last in rows:
                        valid &= not last.startswith("incomplete")
                        ticks += int(last.startswith("T\t"))
                receipt.update(ticks=ticks, complete=valid and ticks > 0 and last.startswith("E\t"))
            write(dest/"finished.json", receipt)
        require(receipt["executable_after"] == expected, "Executable changed")
        require(receipt["observer_present"] == bool(probe), "Wrong test condition")
        require(receipt.get("complete", True), "Partial layer trace")
    finally:
        run(*CTL, "uninstall", device, app_id)


def main():
    app = reference()
    build()
    prepare_gestures()
    hinge = hinge_tool()
    failures = {}
    rows = ["Active", "Opacity", "Plain", "Single"]
    visits = [("original", rows), ("contrast", rows)] + [("layers", [row]) for row in rows]
    with iphone("table", "27.1", "iPhone-Duo") as device:
        flags = fold_cover(device, RESULTS, hinge)
        bounds = size((RESULTS / "cover.png").read_bytes())
        for mode, cases in visits:
            suffix = "-" + cases[0].lower() if mode == "layers" else ""
            out = RESULTS / (mode + suffix)
            print(out.name, flush=True)
            try:
                trial(device, flags, bounds, app, out, mode, cases)
            except Exception:
                traceback.print_exc()
                failures[out.name] = traceback.format_exc()
            write(RESULTS / "failures.json", failures)
    if failures:
        raise RuntimeError(", ".join(failures))


if __name__ == "__main__":
    main()
