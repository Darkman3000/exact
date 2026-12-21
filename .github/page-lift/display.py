"""Hold each row on both builds of #6819 on the same iOS 27.1 Duo."""
import json
import os
import plistlib
import shutil
import struct
import subprocess as sp
import time
import sys
from contextlib import nullcontext
from pathlib import Path

import build as releases_to_check
import check
from last_item import inputs, pins
releases_to_check.inputs, releases_to_check.PINS = inputs, pins

from build import TEMP
from check import CTL, RESULTS, device_name, gestures, iphone, prepare_gestures, run, write
from paired import LAYERS, WINDOW, build, host_window, pack, viewer
from watch import fold_cover, hinge_tool, products, require, sha, verify_installed


def clock():
    return time.monotonic_ns(), time.time_ns()


def size(png):
    require(png.startswith(b'\x89PNG\r\n\x1a\n\0\0\0\rIHDR'), "Missing screen")
    return struct.unpack(">II", png[16:24])


def trial(device, flags, bounds, app, dest, variant, bundle, row):
    info = plistlib.loads((app / "Info.plist").read_bytes())
    app_id, name = info["CFBundleIdentifier"], info["CFBundleExecutable"]
    require(name == {"Delete": "List", "Tap": "Tap"}[row], name)
    def container(kind):
        return Path(sp.check_output([*CTL, "get_app_container", device, app_id, kind], text=True).strip())

    def executable():
        return verify_installed(device, app, app_id)[name]

    expected = sha((app/name).read_bytes())
    dest.mkdir()
    run(*CTL, "install", device, app)
    try:
        require(executable() == expected, "Wrong installed binary")
        tmp = container("data")/"tmp"
        trace = tmp/"row-layers.tsv"
        require(not trace.exists(), "Stale trace")
        env = os.environ.copy()
        env.pop("TEST_RUNNER_ROW_PROBE", None)
        probe = None
        if variant == "layers":
            tmp.mkdir(exist_ok=True)
            path = tmp/LAYERS.name
            shutil.copy2(LAYERS, path)
            probe = sha(path.read_bytes())
            require(probe == sha(LAYERS.read_bytes()), "Wrong probe")
            env["TEST_RUNNER_ROW_PROBE"] = str(path)
        write(dest/"visit.json", dict(executable=expected, probe=probe, screen=bounds, started=clock()))
        try:
            with host_window(device_name(), dest, bundle) if variant == 'plain' else nullcontext():
                gestures(device, flags, folder=dest, only=[row], film=False,
                         drive=lambda *a, **kw: run(*a, **kw, env=env, timeout=480))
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


def releases(arm):
    receipts = TEMP / arm / "files"
    receipts.mkdir(parents=True)
    apps = products(TEMP / f"{arm}.zip", os.environ[arm.upper()+"_SHA"], arm, receipts)
    shutil.copytree(receipts, RESULTS / arm)
    for path in apps.values():
        run("codesign", "--verify", "--strict", path)
    return apps


def hashes(folder):
    return {str(p.relative_to(folder)): sha(p.read_bytes())
            for p in folder.rglob("*") if p.is_file()}


def setup(arm):
    apps = releases(arm)
    build()
    prepare_gestures()
    hinge = hinge_tool()
    write(RESULTS / "ready.json", dict(
        arm=arm,
        apps={key: [str(app), hashes(app)] for key, app in apps.items()},
        tools={str(p): sha(p.read_bytes()) for p in (LAYERS, WINDOW, hinge)},
        hinge=str(hinge)))


def visit(arm, row, mode):
    out = RESULTS / (row + "-" + mode)
    out.mkdir()
    ready = json.loads((RESULTS / "ready.json").read_bytes())
    require(ready["arm"] == arm and mode in ("plain", "layers"), "visit")
    hinge = Path(ready["hinge"])
    for p in (LAYERS, WINDOW, hinge):
        require(sha(p.read_bytes()) == ready["tools"][str(p)], str(p))

    path, expected = ready["apps"][{"Delete": "empty", "Tap": "tap"}[row]]
    app = Path(path)
    require(expected and hashes(app) == expected, "Changed release")
    check.RESULTS = out
    with iphone(row + "-" + mode, "27.1", "iPhone-Duo") as device:
        window = viewer(device, out)
        flags = fold_cover(device, out, hinge)
        bounds = size((out / "cover.png").read_bytes())
        trial(device, flags, bounds, app, out / "frames", mode, window, row)
    require(hashes(app) == expected, "Changed release after visit")


if __name__ == "__main__":
    os.environ.pop("TEST_RUNNER_ROW_PROBE", None)
    {"setup": setup, "visit": visit}[sys.argv[1]](os.environ["ARM"], *sys.argv[2:])
