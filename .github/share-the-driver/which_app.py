"""Check what each compiled Mac test would pass to the shared fixture."""
import difflib
import json
import os
import subprocess as sp
from pathlib import Path
from tempfile import TemporaryDirectory

import window as mac

mail = Path("host/macos/tests/mail")
target = mail / "mod.rs"
cases = json.loads((mac.HERE / "cases.json").read_bytes())


def patch(text):
    anchor = '    let name = format!("List{case}");'
    assert text.count(anchor) == 1
    result = text.replace(anchor, (mac.HERE / "record.rs").read_text() + anchor)
    return "".join(difflib.unified_diff(
        text.splitlines(True), result.splitlines(True),
        fromfile=f"a/{target}", tofile=f"b/{target}")).encode()


def log(folder, step, cell, args, env=None):
    tree = mac.verify(cell)
    path = folder / step
    with path.open("xb") as f:
        result = sp.run(args, env=env, stdout=f, stderr=sp.STDOUT, timeout=3300)
    assert mac.verify(cell) == tree
    mac.record(folder / (step + ".json"), dict(
        command=args, tree=tree, exit=result.returncode, log=mac.digest(path)))
    output = path.read_text()
    if result.returncode:
        print(output[-3000:], flush=True)
        result.check_returncode()
    return output


def tests(cell, folder):
    folder.mkdir()
    built = log(folder, "build", cell, [
        "cargo", "test", "--locked", "-p", "exact-macos", "--test", "appkit_hardware",
        "--no-run", "--message-format=json-render-diagnostics"])
    messages = [json.loads(line) for line in built.splitlines() if line.startswith('{"reason":')]
    exe, = [x["executable"] for x in messages if x.get("executable") and
            x["target"]["name"] == "appkit_hardware"]
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    assert Path(exe).resolve().is_relative_to(target_dir)
    checksum = mac.digest(Path(exe))
    inventory = {}
    for scope, flags in [("all", []), ("deferred", ["--ignored"])]:
        inventory[scope] = log(folder, scope, cell, [exe, "--list", *flags])
        assert all(name + ": test" in inventory[scope].splitlines() for name in cases)
    ignored = log(folder, "skips", cell, [exe, "--exact", *cases, "--test-threads=1"])
    summary(ignored, 0, len(cases))
    for test, (reason, *_) in cases.items():
        assert f"test {test} ... ignored, {reason}" in ignored.splitlines(), test
    mac.record(folder / "unit.json", {"path": exe, "sha256": checksum})
    assert mac.digest(Path(exe)) == checksum
    return exe, inventory


def summary(text, passed, ignored):
    expected = f"test result: ok. {passed} passed; 0 failed; {ignored} ignored;"
    assert sum(line.startswith(expected) for line in text.splitlines()) == 1


def capture(cell, folder, inventory):
    delta = patch(target.read_text())
    observed = {"pin": cell["pin"], "test_tree": cell["probe"]}
    mac.verify(cell)
    sp.run(["git", "apply", "--index"], input=delta, check=True)
    try:
        exe, names = tests(observed, folder)
        assert names == inventory
        with TemporaryDirectory() as d:
            env = dict(os.environ, EXACT_RECORD_LIST_CASES=d)
            visit = log(folder, "calls", observed, [exe, "--exact", *cases, "--ignored",
                                                      "--test-threads=1"], env)
            summary(visit, len(cases), 0)
            assert set(os.listdir(d)) == cases.keys()
            result = {}
            for test, (_, worker, title, app, view) in cases.items():
                path = Path(d, test)
                expected = [worker, title, (mail / app).read_text(), (mail / view).read_text()]
                assert json.loads(path.read_bytes()) == expected, test
                result[test] = mac.digest(path)
        mac.record(folder / "observed.json", result)
        return result
    finally:
        mac.verify(observed)
        sp.run(["git", "apply", "-R", "--index"], input=delta, check=True)
        mac.verify(cell)


def compare():
    root = mac.OUT
    seen = []
    for arm in ("both-old", "both"):
        cell = mac.cells[arm]
        mac.OUT = root / arm
        mac.OUT.mkdir()
        mac.prepare(cell)
        _, inventory = tests(cell, mac.OUT / "clean")
        recorded = capture(cell, mac.OUT / "recorded", inventory)
        seen.append((inventory, recorded))
    assert seen[0] == seen[1]
    mac.record(root / "same-calls.json", dict(tests=len(recorded), names_match=True))

    # Run the real drivers after removing the probe.
    cell = mac.cells["both"]
    real = mac.OUT / "real"
    exe, clean = tests(cell, real)
    assert clean == inventory
    live = [
        "menus::shelf_keeps_its_last_file_in_the_dock",
        "mail::video::list_video_on_appkit", "mail::video::list_video_on_main",
    ]
    for name in live:
        text = log(real, name.replace("::", "-"), cell,
                   [exe, "--exact", name, "--ignored", "--test-threads=1", "--nocapture"])
        summary(text, 1, 0)


if __name__ == "__main__":
    compare()
