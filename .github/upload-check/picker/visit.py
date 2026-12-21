"""Send ranges from a built Exact app through its own picker, file store and HTTP client."""
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import platform
import re
import runpy
import shutil
import subprocess
import sys
import time

KIT = Path(__file__).resolve().parent
HOME = Path(os.environ["RUNNER_TEMP"])
OUT = HOME / "receipts"
PRODUCT = "c6cce10d23557f2c74efc2382a224c5dc3fca762"
TREE = "814f8fb1c5be2dc3773cafd195a689752072f69e"
HOST = "x86_64-pc-windows-msvc"
PART = 5 * 1024**2


def digest(path):
    with path.open("rb") as file:
        return file_digest(file, "sha256").hexdigest()


def record(path, value):
    with path.open("x", encoding="utf8") as file:
        json.dump(value, file, indent=2)


def family(pid):
    query = (
        "ConvertTo-Json -Compress @(Get-CimInstance Win32_Process | "
        "Select-Object ProcessId,ParentProcessId,Name,UserModeTime,WriteTransferCount)"
    )
    try:
        data = subprocess.check_output(
            ["powershell", "-NoProfile", "-NonInteractive", "-Command", query],
            stderr=subprocess.DEVNULL, timeout=15, encoding="ascii", errors="replace",
        )
    except (OSError, subprocess.SubprocessError):
        return None
    rows = json.loads(data)
    ids = {pid}
    while children := {r["ProcessId"] for r in rows if r["ParentProcessId"] in ids} - ids:
        ids |= children
    return [r for r in rows if r["ProcessId"] in ids]


def snapshot(pid, log, start):
    size = log.stat().st_size
    with log.open("rb") as file:
        file.seek(max(0, size - 65536))
        errors = re.findall(rb"^error(?:\[.*\])?: (.{1,120})", file.read(), flags=re.M)
    return {
        "seconds": time.monotonic() - start, "logLength": size, "hasError": bool(errors),
        "processes": family(pid), "observedPid": pid,
    }


def wait(child, log, start, limit, progress):
    while True:
        try:
            return child.wait(timeout=max(0, min(60, start + limit - time.monotonic())))
        except subprocess.TimeoutExpired:
            point = snapshot(child.pid, log, start)
            progress.append(point)
            print(round(point["seconds"]), "s", point["logLength"], "log bytes", flush=True)
            if time.monotonic() >= start + limit:
                if child.poll() is not None:
                    return child.returncode
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(child.pid)], timeout=15)
                child.wait(timeout=15)
                return "timeout"


def run(name, *args, limit=600):
    start = time.monotonic()
    args = list(map(str, args))
    progress = []
    print(name, flush=True)
    raw = HOME / (name + ".txt")
    with raw.open("x+b") as log:
        child = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
        status = wait(child, raw, start, limit, progress)
        log.seek(0)
        with (OUT / (name + ".log")).open("xb") as receipt:
            for line in log:
                receipt.write(re.sub(rb"/put/[^\s'\x22]*", b"/put/[cut]", line))
    record(OUT / (name + ".json"), {
        "command": args, "exit": status, "seconds": time.monotonic() - start,
        "progress": progress, "bytesFree": shutil.disk_usage(HOME).free,
    })
    if status != 0:
        raise RuntimeError(f"{name} exited with {status}. See {name}.log")


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def prepare():
    assert platform.system() == "Windows"
    run("fetch", "git", "fetch", "--no-tags", "origin", PRODUCT)
    run("checkout", "git", "checkout", "--detach", PRODUCT)
    assert git("rev-parse", "HEAD", "HEAD^{tree}").splitlines() == [PRODUCT, TREE]
    assert not git("status", "--porcelain", "--untracked-files=no")
    record(OUT / "pins.json", {
        "recipe": os.environ["GITHUB_SHA"], "product": PRODUCT, "tree": TREE,
        "machine": platform.platform(), "python": sys.version,
        "kit": {p.relative_to(KIT).as_posix(): digest(p) for p in KIT.rglob("*") if p.is_file()},
    })

    run("rustup", "rustup", "toolchain", "install")
    run("rustc", "rustc", "-vV")
    rust = set((OUT / "rustc.log").read_text(encoding="utf8").splitlines())
    assert {"host: " + HOST, "release: 1.100.1"} <= rust
    run("bun", "bun", "--version")
    assert (OUT / "bun.log").read_text().strip() == "1.4.2"
    run("deps", "bun", "install", "--frozen-lockfile")
    run("hermes", "cargo", "run", "--locked", "--manifest-path",
        "vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml", "--", "--target", HOST)


def verify(mode, movie, parts, out):
    visit = json.loads((out / "visit.json").read_bytes())
    assert not visit["errors"] and visit["host"] == "windows" and visit["mode"] == mode
    screens = visit["screens"]
    assert screens[-2]["action"] == "finished"
    launches = [s["pid"] for s in screens if s["action"] == "opened-the-app"]
    assert len(launches) == len(set(launches)) == (2 if mode == "reel" else 1)
    assert [s["pid"] for s in screens if s["action"] == "quit-the-app"] == launches
    arrivals = [s for s in visit["server"] if s["action"] == "compared"]
    size = movie.stat().st_size
    last = (size + PART - 1) // PART
    expected = ([(1, 200), (2, 403), *[(p, 200) for p in range(2, last + 1)]]
                if mode == "reel" else [(last - 1, 200), (last, 200)])
    assert [(s["part"], s["status"]) for s in arrivals] == expected

    assembled = sha256()
    with movie.open("rb") as file:
        for s in arrivals:
            offset = (s["part"] - 1) * PART
            assert (s["start"], s["length"]) == (offset, min(PART, size - offset))
            file.seek(offset)
            assert sha256(file.read(PART)).hexdigest() == s["sha256"]
            if mode == "reel" and s["status"] == 200:
                data = (parts / (movie.name + ".part-" + str(s["part"]))).read_bytes()
                assert sha256(data).hexdigest() == s["sha256"]
                assembled.update(data)
    if mode == "reel":
        assert assembled.hexdigest() == digest(movie)
    else:
        assert size > 2**32
    record(out / "checked.json", {
        "processes": launches, "puts": expected, "sourceBytes": size,
        "assembledSha256": assembled.hexdigest() if mode == "reel" else None,
    })


def build():
    app = HOME / "footage"
    shutil.copytree(KIT / "footage", app)
    run("types", "bun", "scripts/exact.mjs", "contract", "types", app / "app.contract",
        "-o", app / "app.contract.d.ts")
    run("windows-app", "bun", "host/windows/build.mjs", app, limit=2700)
    build = app / "dist-windows"
    assert list(build.glob("*.exe"))
    record(OUT / "build.json", {
        p.relative_to(build).as_posix(): digest(p) for p in build.rglob("*") if p.is_file()
    })


def drive():
    app = HOME / "footage"
    films = HOME / "clips"
    films.mkdir()
    sample = runpy.run_path(str(KIT / "sample.py"))
    movies = [sample["prepare"](sample["FILM"], films / name) for name in sample["SAMPLES"]]
    record(films / "where-each-frame-goes.json", movies)
    record(OUT / "clips.json", movies)
    for mode, movie in zip(("reel", "large"), movies, strict=True):
        parts = HOME / (mode + "-parts")
        parts.mkdir()
        out = OUT / mode
        out.mkdir()
        run(mode, "bun", KIT / "drive.mjs", "windows", mode, app, films, parts, out)
        verify(mode, films / movie["name"], parts, out)


if __name__ == "__main__":
    step, = sys.argv[1:]
    if step != "prepare":
        assert git("rev-parse", "HEAD", "HEAD^{tree}").splitlines() == [PRODUCT, TREE]
    {"prepare": prepare, "build": build, "drive": drive}[step]()
