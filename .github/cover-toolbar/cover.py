"""Start with a fresh, closed, portrait Duo for each build."""
import hashlib
import json
import os
import re
import struct
import subprocess as sp
import uuid
from contextlib import contextmanager
from pathlib import Path

CTL = ["xcrun", "simctl"]
OUT = Path(os.environ["RUNNER_TEMP"], "results")


def read(*args):
    return sp.check_output(args, text=True, timeout=420).strip()


def write(filename, **facts):
    (OUT / filename).write_text(json.dumps(facts, indent=2) + "\n")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def small_display(message):
    sizes = re.findall(r"(--display=\d+)\s+[^\n]*?\b(\d+)x(\d+)\b", message)
    small, big = sorted((int(w)*int(h), flag) for flag, w, h in sizes)
    assert small[0] < big[0] and small[1] != big[1], sizes
    return small[1]


def screenshot(device):
    path = OUT / "cover.png"
    cmd = [*CTL, "io", device, "screenshot"]
    shot = sp.run([*cmd, path], capture_output=True, text=True, timeout=60)
    flags = [small_display(shot.stderr)] if shot.returncode else []
    if flags:
        read(*cmd, *flags, path)
    pixels = path.read_bytes()
    assert pixels[:8] == b"\x89PNG\r\n\x1a\n" and pixels[12:16] == b"IHDR"
    w, h = struct.unpack_from(">II", pixels, 16)
    assert 0 < w < h, (w, h)
    write("panels.json", message=shot.stderr, display=flags, pixels=[w, h])
    return flags


def find_duo(sims, model):
    pair, = (
        (r, d)
        for r in sims["runtimes"] if r["name"] == "iOS 27.2" and r["isAvailable"]
        for d in r["supportedDeviceTypes"] if d["identifier"] == model
    )
    return pair


@contextmanager
def closed_duo():
    helper = Path(read("bun", "-e", """
import { compiledHingeHelper } from "./scripts/duo/hinge.mjs"
console.log(compiledHingeHelper())
"""))
    read("codesign", "--verify", "--strict", helper)
    model = "com.apple.CoreSimulator.SimDeviceType.iPhone-Duo"
    sims = json.loads(read(*CTL, "list", "runtimes", "-j"))
    runtime, duo = find_duo(sims, model)
    name = "First route " + os.environ["GITHUB_RUN_ID"]
    device = read(*CTL, "create", name, model, runtime["identifier"])
    uuid.UUID(device)
    hinge = [*CTL, "spawn", device, helper]
    try:
        write("device.json", name=name, device=device, helper=sha(helper),
              runtime={k: runtime[k] for k in ("identifier", "version", "buildversion")}, model=duo)
        read(*CTL, "bootstatus", device, "-b")
        read(*hinge, "fold", "0")
        read(*hinge, "orient", "portrait")

        def confirm(file):
            degrees = float(read(*hinge, "angle"))
            write(file, degrees=degrees)
            assert abs(degrees) < 1, degrees

        confirm("at-start.json")
        try:
            yield device, screenshot(device)
        finally:
            confirm("at-end.json")
    finally:
        try:
            sp.run([*CTL, "shutdown", device], timeout=180)
        finally:
            read(*CTL, "delete", device)
