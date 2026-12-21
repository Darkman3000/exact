"""Build colin-hunt's apps from #5361 and #6819 with the stock release tool."""
import json
import sys
import traceback
from pathlib import Path

import build
from appkit import git

here = Path(__file__).resolve().parent
pins = json.loads((here / "sources.json").read_bytes())


def verify(revision, tree):
    if git("rev-parse", "HEAD") != revision or git("write-tree") != tree:
        raise ValueError("Wrong pin")
    build.run("git", "diff", "--exit-code")
    build.run("git", "diff", "--cached", "--check")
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
    config = json.loads((build.HELLO / "app.json").read_bytes())
    config["name"] = config["short_name"] = config["app"]["name"] = title
    config["id"] = config["app"]["id"] = "org.example." + name
    build.write(folder / "app.json", config)
    (folder / "app.contract").write_text(source)
    return folder


def pager_recipe(out):
    receipt = json.loads((out / "product.json").read_bytes())["result"]
    binary = Path(receipt["executable"])
    product = binary.parent.parent
    with (out / "uuid").open("w") as log:
        build.run("xcrun", "dwarfdump", "--uuid", binary, stdout=log)
    for name in ("link.map", "symbols.txt"):
        (out / name).write_bytes((product / name).read_bytes())
    target = Path("target").resolve()
    local = sorted(product.rglob("core-links.rs"))
    if len(local) != 1:
        raise RuntimeError(f"Expected one set of links under {product}, got {len(local)}")
    links = local[0]
    (out / "core-links.rs").write_bytes(links.read_bytes())
    fingerprints = {}
    for d in links.parent.rglob(".fingerprint"):
        for pattern in ("exact-apple-*/lib-*.json", "exact-core-engine-*/lib-*.json"):
            for path in d.glob(pattern):
                row = json.loads(path.read_bytes())
                fingerprints[str(path.relative_to(target))] = {
                    "sha256": build.digest(path),
                    "flags": row["rustflags"],
                    "features": row["features"],
                    "kind": row["compile_kind"],
                }
    build.write(out / "archive.json", {
        "generated": str(links.relative_to(target)),
        "sha256": build.digest(links),
        "fingerprints": fingerprints,
    })
    if not any("exact-apple-session-" in name for name in fingerprints):
        raise RuntimeError("Missing session build recipe")


def compare(topic):
    for name, expected in pins["hashes"].items():
        if build.digest(here / name) != expected:
            raise ValueError(name)
    revision = pins[topic]["revision"]
    build.checkout(revision)
    verify(revision, pins[topic]["tree"])

    apps = [fixture(build.TEMP / "apps", *case) for case in cases(topic)]
    failures = []
    for arm, key in [("stock", "tree")] + ([("patched", "reporter")] if topic == "row" else []):
        if key == "reporter":
            build.run("git", "apply", "--index", "--whitespace=error-all", here / "reporter.patch")
        tree = pins[topic][key]
        verify(revision, tree)
        build.run("cargo", "build", "--locked", "-p", "exact-apple-tool", "--bin", "exact-apple-tool")
        for folder in apps:
            out = build.RESULTS / arm / folder.name
            out.mkdir(parents=True)
            print(arm, folder.name, flush=True)
            build.write(out / "before.json", verify(revision, tree))
            try:
                build.build(folder, out)
                if topic == "pager":
                    pager_recipe(out)
            except Exception:
                failures.append((arm, folder.name))
                (out / "error.txt").write_text(traceback.format_exc())
                for file in ["error.txt", "build.log", "product.json"]:
                    if (out / file).exists():
                        print((out / file).read_text()[-1600:], flush=True)
            finally:
                build.write(out / "after.json", verify(revision, tree))
    if failures:
        raise RuntimeError(failures)


if __name__ == "__main__":
    compare(sys.argv[1])
