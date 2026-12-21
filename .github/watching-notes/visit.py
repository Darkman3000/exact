"""Watch a cold launch from outside the unmodified app's window."""
import ctypes as c
import json
import os
import re
import sys
import time
import traceback
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import cover
import paired
import release
from audit import KIT, matches, manifest, releases
from notes import APP, CASES, OUT, create, record, run, sha
from watch import verify_installed

READ = KIT/"read-word"
CTL = cover.CTL
ARM = os.environ["ARM"]


def display_clock():
    class Scale(c.Structure):
        _fields_ = [("numer", c.c_uint32), ("denom", c.c_uint32)]
    lib = c.CDLL("/usr/lib/libSystem.B.dylib")
    scale = Scale()
    assert lib.mach_timebase_info(c.byref(scale)) == 0
    tick = lib.mach_absolute_time
    tick.restype = c.c_uint64
    return lambda: tick() * scale.numer / scale.denom / 1e9


def build():
    base = ["xcrun", "--sdk", "macosx"]
    root = cover.read(*base, "--show-sdk-path")
    facts = {}
    for path, source, frameworks in [
        (paired.WINDOW, "Window.m", "AppKit ScreenCaptureKit CoreGraphics CoreMedia CoreVideo"),
        (READ, "Read.m", "AppKit ScreenCaptureKit ApplicationServices ImageIO Vision"),
    ]:
        libs = [arg for name in frameworks.split() for arg in ("-framework", name)]
        run(OUT/path.name, [*base, "clang", "-isysroot", root, "-mmacosx-version-min=15.0",
                           "-fobjc-arc", "-fblocks", "-O2", KIT/source, "-o", path, *libs])
        cover.read("codesign", "-f", "-s", "-", path)
        cover.read("codesign", "--verify", "--strict", path)
        facts[path.name] = dict(executable=sha(path), source=sha(KIT/source))
    record(OUT/"recorders.json", facts)


def document(p):
    return json.loads(p.read_bytes())


@contextmanager
def film(d, name, viewer, clock):
    d.mkdir()
    start = clock()
    with paired.host_window(name, d, viewer):
        yield
        end = clock()
    capture = document(d/"capture.json")
    assert capture["ready"] and capture["bytes_match"] and not capture["skipped"]
    window, *rows = (line.split() for line in (d/"window.tsv").read_text().splitlines())
    complete = [r for r in rows if r[0] == "0"]
    assert complete and start <= float(window[6]) <= float(complete[0][4]) <= end
    record(d/"interval.json", dict(firstReceived=float(complete[0][4]), start=start, stop=end,
           frames=int(rows[-1][1]), window=int(window[0])))


def launch(device, title, d, viewer, bundle, clock):
    with film(d/"cold", title, viewer, clock):
        cmd = [*CTL, "launch", device, bundle]
        start = clock()
        ack = cover.read(*cmd)
        end = clock()
        time.sleep(6)
        record(d/"launch.json", dict(command=cmd, start=start, reply=ack, end=end))
    assert re.fullmatch(re.escape(bundle) + ": [1-9][0-9]*", ack), ack
    interval = document(d/"cold/interval.json")
    assert interval["firstReceived"] <= start <= end < interval["stop"]
    return interval["window"]


def add_a_note(device, title, viewer, window, d, clock, flags, has_tabs):
    def see(name, word="", expect=""):
        for i in range(4):
            dest = d/name/f"look-{i}"
            dest.parent.mkdir(exist_ok=True)
            cmd = [READ, title, viewer, dest.with_suffix(".png"), word]
            result = json.loads(run(dest, cmd))
            matches(result["window"], window, "device window")
            if word:
                if "afterTap" in result:
                    matches(len(result["hits"]), 1, "word at point")
                    return
            else:
                lines = (line["line"] for line in result["lines"])
                if any(re.search(rf"\b{re.escape(expect)}\b", s, re.I) for s in lines):
                    return
            time.sleep(0.3)
        raise ValueError(f"Could not {'tap' if word else 'read'} {word or expect}")

    with film(d/"menu", title, viewer, clock):
        see("empty", expect="No notes yet")
        see("add", "Add")
        see("choose", "New note")
        see("saved", expect="1 note")
        time.sleep(0.5)
    if has_tabs:
        with film(d/"archive", title, viewer, clock):
            see("go", "Archive")
            see("other-add", "Add")
            see("other-note", "New note")
            see("back", "Today")
            see("both", expect="2 notes")
    cover.read(*CTL, "io", device, "screenshot", *flags, d/"after.png")


def visit(case, r, clock):
    d = OUT/"-".join(case)
    d.mkdir()
    with r.app(case) as (app, facts):
        check = release.inspect(d, app)
        matches(check, {k: facts["built"][k] for k in check}, d.name)
        record(d/"installing.json", facts)
        bundle = check["id"]
        cover.OUT = d
        serial = CASES.index(case)
        title = f'Desk {os.environ["GITHUB_RUN_ID"]} {ARM} {serial}'
        with cover.closed_duo(title) as (device, flags):
            cover.read(*CTL, "install", device, app)
            record(d/"installed.json", verify_installed(device, app, bundle))
            viewer = paired.viewer(device, d)
            try:
                window = launch(device, title, d, viewer, bundle, clock)
            finally:
                if (d/"launch.json").exists():
                    cover.read(*CTL, "io", device, "screenshot", *flags, d/"first.png")
            add_a_note(device, title, viewer, window, d, clock, flags, case[0] == "tabs")


def main():
    create()
    with releases(ARM) as r:
        matches(os.environ["ARM_REV"], r.pin["commit"], "product")
        matches(sha(APP/"exact.mjs"), r.launcher, "Exact launcher")
        matches(manifest(document(APP/"app.json")), r.manifest, "release manifest")
        build()
        clock = display_clock()
        errors = {}
        for case in CASES:
            print("First launch", ARM, *case, flush=True)
            try:
                visit(case, r, clock)
            except Exception as error:
                d = OUT/"-".join(case)
                (d/"failure.txt").write_text(traceback.format_exc())
                errors[d.name] = str(error)
        record(OUT/"errors.json", errors)
        assert not errors, errors


if __name__ == "__main__":
    main()
