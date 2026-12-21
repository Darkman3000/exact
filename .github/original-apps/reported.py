"""Build colin-hunt's apps from #5361 and #6819 with the stock release tool."""
import hashlib
import json
import os
import plistlib
import shutil
import sys
import traceback
from pathlib import Path

from class_table import classes
from check import RESULTS, archive, checkout, run, write
from appkit import git

here = Path(__file__).resolve().parent
pins = json.loads((here / "sources.json").read_bytes())


def verify(revision, tree):
    if git("rev-parse", "HEAD") != revision or git("write-tree") != tree:
        raise ValueError("Wrong pin")
    run("git", "diff", "--exit-code")
    run("git", "diff", "--cached", "--check")
    if git("ls-files", "--others", "--exclude-standard"):
        raise ValueError("Untracked files")
    return {"base": revision, "tree": tree}


def cases(topic):
    source = (here / f"{topic}.contract").read_text()
    if topic == "pager":
        # Cost of the commit, including the scene update it triggers.
        # Stale selection makes this control unfit to ship.
        action = " scrollend=commit"
        assert source.count(action) == 1
        return [("pager", "Pager", source), ("snap", "Snap", source.replace(action, ""))]
    menu = '          column id="menu"'
    arm = 'contextmenu=aim contextPopover="menu"'
    link = 'link href="/"'
    assert all(source.count(term) == 1 for term in (menu, arm, link))
    tap = source[:source.index(menu)].replace(arm + " ", "").replace(link, "button press=remove")
    assert "contextmenu" not in tap and tap.count("press=remove") == 1
    return [("empty", "List", source), ("tap", "Tap", tap)]


def fixture(directory, name, title, source):
    folder = directory / name
    folder.mkdir(parents=True)
    config = json.loads((Path('apps/hello') / "app.json").read_bytes())
    config["name"] = config["short_name"] = config["app"]["name"] = title
    config["id"] = config["app"]["id"] = "org.example." + name
    write(folder / "app.json", config)
    (folder / "app.contract").write_text(source)
    return folder


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def release(folder, out, legacy):
    args = ["target/debug/exact-apple-tool", "build", "simulator", "core"]
    if not legacy:
        args.append("--manifest-id")
    for file in ["app.contract", "app.json"]:
        shutil.copyfile(folder / file, out / file)
    args += ["--app", str(folder / "app.contract")]
    write(out / "command.json", args)
    product = out / "product.json"
    with product.open("xb") as receipt, (out / "build.log").open("xb") as log:
        run(*args, stdout=receipt, stderr=log)
    report = json.loads(product.read_bytes())
    assert report["exit_code"] == 0 and report["verdict"] == "pass"
    result = report["result"]
    app = Path(result["bundle"]).resolve(strict=True)
    exe = Path(result["executable"]).resolve(strict=True)
    assert app.is_relative_to(Path("target").resolve()) and exe.parent == app
    config = json.loads((out / "app.json").read_bytes())
    if legacy:
        name, identifier = "Hello", f"org.exact.skeleton.{folder.name}-core.release"
    else:
        name, identifier = config["name"], config["id"]
    info = plistlib.loads((app / "Info.plist").read_bytes())
    assert exe.name == name == info["CFBundleExecutable"]
    assert result["identifier"] == identifier == info["CFBundleIdentifier"]
    assert result["executable_bytes"] == exe.stat().st_size
    archive(app, out)
    write(out / "bundle.json", {str(p.relative_to(app)): digest(p)
                               for p in app.rglob("*") if p.is_file()})
    write(out / "link-menu.json", {"present": "LinkMenu" in classes(exe.read_bytes())})
    if legacy:
        for file in ("link.map", "symbols.txt"):
            shutil.copyfile(app.parent / file, out / file)
        with (out / "segments").open("x") as sizes:
            run("xcrun", "size", "-m", exe, stdout=sizes)


def pager_recipe(out):
    receipt = json.loads((out / "product.json").read_bytes())["result"]
    binary = Path(receipt["executable"])
    product = binary.parent.parent
    with (out / "uuid").open("w") as log:
        run("xcrun", "dwarfdump", "--uuid", binary, stdout=log)
    for name in ("link.map", "symbols.txt"):
        (out / name).write_bytes((product / name).read_bytes())
    target = Path("target").resolve()
    local = sorted(product.rglob("core-links.rs"))
    if len(local) != 1:
        raise RuntimeError(f"Expected one set of links under {product}, got {len(local)}")
    links = local[0]
    (out / "core-links.rs").write_bytes(links.read_bytes())
    fingerprints = {}
    for pattern in ("lib-exact_apple_*.json", "lib-exact_core_engine.json"):
        for path in links.parent.rglob("fingerprint/" + pattern):
            row = json.loads(path.read_bytes())
            fingerprints[str(path.relative_to(target))] = {
                "sha256": digest(path),
                "flags": row["rustflags"],
                "features": row["features"],
                "kind": row["compile_kind"],
            }
    write(out / "archive.json", {
        "generated": str(links.relative_to(target)),
        "sha256": digest(links),
        "fingerprints": fingerprints,
    })
    if not any(Path(name).name == "lib-exact_apple_session.json" for name in fingerprints):
        raise RuntimeError("Missing session build recipe")


def compare(topic):
    for name, expected in pins["hashes"].items():
        if digest(here / name) != expected:
            raise ValueError(name)
    revision = pins[topic]["revision"]
    checkout(revision)
    verify(revision, pins[topic]["tree"])

    apps = [fixture(Path(os.environ['RUNNER_TEMP']) / "apps", *case) for case in cases(topic)]
    if topic == "row":
        apps.append(shutil.copytree("apps/hello", apps[0].parent / "hello"))
    failures = []
    for arm, key in [("stock", "tree")] + ([("optional", "optional")] if topic == "row" else []):
        if key == "optional":
            for name in ["reporter.patch", "optional-menu.patch"]:
                run("git", "apply", "--index", "--whitespace=error-all", here / name)
        tree = pins[topic][key]
        verify(revision, tree)
        run("cargo", "build", "--locked", "-p", "exact-apple-tool", "--bin", "exact-apple-tool")
        for folder in apps:
            out = RESULTS / arm / folder.name
            out.mkdir(parents=True)
            print(arm, folder.name, flush=True)
            write(out / "before.json", verify(revision, tree))
            try:
                release(folder, out, legacy=topic == 'row')
                if topic == "pager":
                    pager_recipe(out)
            except Exception:
                failures.append((arm, folder.name))
                (out / "error.txt").write_text(traceback.format_exc())
                for file in ["error.txt", "build.log", "product.json"]:
                    if (out / file).exists():
                        print((out / file).read_text()[-1600:], flush=True)
            finally:
                write(out / "after.json", verify(revision, tree))
    if failures:
        raise RuntimeError(failures)


if __name__ == "__main__":
    compare(sys.argv[1])
