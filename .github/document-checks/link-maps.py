"""Ask the release linker which symbols made it into Shelf's __text section."""

from hashlib import sha256
import json
import os
from pathlib import Path
from runpy import run_path
import subprocess
import sys


def instrument(source):
    call = b"    link_swift_product(&mut swift_args, &work_dir, &stage_exec, selected.worlds)"
    hook = b'''    let map = std::env::var("EXACT_SHELF_MAP").expect("link map");
    assert!(!std::path::Path::new(&map).exists(), "would replace the first map");
    swift_args.extend(["-Xlinker".to_owned(), "-map".into(), "-Xlinker".into(), map]);
'''
    if source.count(call) != 1:
        raise ValueError("expected one final link")
    return source.replace(call, hook + call)


def make_map(arm):
    kit = run_path(str(Path(__file__).with_name("release.py")))
    git, check = kit["git"], kit["check"]
    case = {"stock": "Shelf", "settings": "Unchanged"}[arm]
    root, dest = kit["ROOT"], kit["OUT"] / arm / case
    dest.mkdir(parents=True)
    git("checkout", "-q", "--detach", kit["PINS"][arm][0])
    check(arm)

    name = "host/macos/src/build.rs"
    source = root / name
    original = source.read_bytes()
    if original != subprocess.check_output(["git", "show", "HEAD:" + name]):
        raise RuntimeError("expected the original compiler source")
    traced = instrument(original)
    try:
        source.write_bytes(traced)
        if git("status", "--porcelain=v1", "-uall").split() != ["M", name]:
            raise RuntimeError("expected only the link map option")
        (dest / "producer.patch").write_text(git("diff", "HEAD") + "\n")
        with (dest / "producer.log").open("xb") as out:
            subprocess.run(
                ["cargo", "build", "--locked", "-p", "exact-cli", "--bin", "exact"],
                stdout=out, stderr=subprocess.STDOUT, check=True, cwd=root,
            )
    finally:
        if source.read_bytes() != traced:
            raise RuntimeError("unexpected changes to the traced compiler")
        source.write_bytes(original)
        check(arm)

    app = kit["TEMP"] / "issue-Shelf"
    exact = root / "target/debug/exact"
    kit["stage"](case, app, "Shelf", "stock")

    sources = list(app.iterdir())

    def inputs():
        files = {f.name: kit["digest"](f) for f in sources}
        return {
            "commit": kit["PINS"][arm], "files": files,
            "manifest": json.loads((app / "app.json").read_bytes()),
            "cli": kit["digest"](exact), "compilerSource": sha256(original).hexdigest(),
            "compilerWithMapFlag": sha256(traced).hexdigest(),
        }

    note = inputs()
    kit["record"](dest / "inputs.json", note)
    os.environ["EXACT_SHELF_MAP"] = str(dest / "Shelf.map")
    kit["logged"](arm, dest, "build", app, exact, "build", "macos", "--release", "--json")
    del os.environ["EXACT_SHELF_MAP"]
    kit["keep"](app, dest, "Shelf")
    if note != inputs() or not (dest / "Shelf.map").read_bytes().startswith(b"# Path:"):
        raise RuntimeError("cannot match the map to this build")
    check(arm)


if __name__ == "__main__":
    make_map(sys.argv[1])
