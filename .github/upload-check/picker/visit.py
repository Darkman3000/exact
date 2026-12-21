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


def run(name, *args, limit=600):
    start = time.monotonic()
    args = list(map(str, args))
    print(name, flush=True)
    with (HOME / (name + ".txt")).open("x+b") as log:
        try:
            r = subprocess.run(args, stdout=log, stderr=subprocess.STDOUT, timeout=limit)
            status = r.returncode
        except subprocess.TimeoutExpired:
            status = "timeout"
        log.seek(0)
        with (OUT / (name + ".log")).open("xb") as receipt:
            for line in log:
                receipt.write(re.sub(rb"/put/[^\s'\x22]*", b"/put/[cut]", line))
    record(OUT / (name + ".json"), {
        "command": args, "exit": status, "seconds": time.monotonic() - start,
        "bytesFree": shutil.disk_usage(HOME).free,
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


def drive():
    app = HOME / "footage"
    shutil.copytree(KIT / "footage", app)
    run("types", "bun", "scripts/exact.mjs", "contract", "types", app / "app.contract",
        "-o", app / "app.contract.d.ts")
    run("windows-app", "bun", "host/windows/build.mjs", app, limit=1500)
    build = app / "dist-windows"
    assert list(build.glob("*.exe"))
    record(OUT / "build.json", {
        p.relative_to(build).as_posix(): digest(p) for p in build.rglob("*") if p.is_file()
    })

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
    prepare()
    drive()
