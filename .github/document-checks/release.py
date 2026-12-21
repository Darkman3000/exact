import hashlib
import json
import os
import plistlib
import subprocess as sp
import sys
import time
import traceback
from pathlib import Path

ROOT = Path(os.environ["GITHUB_WORKSPACE"])
TEMP = Path(os.environ["RUNNER_TEMP"]).resolve()
OUT = TEMP / "results"
HERE = Path(__file__).resolve().parent
PINS = json.loads((HERE / "plain.json").read_bytes())


def cmd(*args):
    return sp.check_output(args, cwd=ROOT, text=True, timeout=300).strip()


def git(*args):
    return cmd("git", *args)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def record(path, value):
    with path.open("x") as f:
        json.dump(value, f, ensure_ascii=False, indent=2)


def check(arm):
    assert git("log", "-1", "--format=%H %T").split() == PINS[arm]
    assert not git("status", "--porcelain")


def logged(arm, dest, tag, cwd, *args):
    args = list(map(str, args))
    check(arm)
    print(arm, dest.name, *args, flush=True)
    start = time.time()
    load = cmd("uptime")
    env = dict(os.environ, EXACT=str(ROOT), EXACT_FEEDBACK="0")
    prompt = dest / (tag + ".log")
    report = dest / (tag + ".stdout")
    with prompt.open("xb") as err, report.open("xb") as out:
        r = sp.run(args, cwd=cwd, env=env, stdout=out, stderr=err, timeout=5000)
    check(arm)
    record(dest / (tag + ".json"), dict(
        recipe=os.environ["GITHUB_SHA"], arm=arm, product=PINS[arm],
        start=start, end=time.time(), loads=[load, cmd("uptime")], command=args, cwd=str(cwd),
        exit=r.returncode, stdout=digest(report), log=digest(prompt)))
    if r.returncode:
        for file in (report, prompt):
            print(file.read_bytes()[-1600:].decode(errors="replace"))
        r.check_returncode()


def named_size():
    return {"settings": dict(width=540, height=560, minWidth=540, minHeight=520)}


def settings(source, arm):
    manifest = json.loads(source)
    host = manifest["host"]["macos"]
    assert arm in PINS and host["activationPolicy"] == "regularWhenOpen"
    if arm not in ("dock", "both"):
        host["activationPolicy"] = "accessory"
    host["window"] = dict(
        width=1140, height=720, minWidth=820, minHeight=540, keepRunning=True)
    if arm in ("settings", "both"):
        host["window"]["named"] = named_size()
    return manifest


def cases(arm):
    yield "Shelf", "Shelf", arm
    yield "Hello", "Hello", arm
    if arm not in ("stock", "common"):
        yield "Unchanged", "Shelf", "stock"
    yield "NoNamedLink", "Shelf", "stock"
    if arm in ("settings", "both"):
        yield "UnusedSetting", "Shelf", "settings"
        yield "UnusedHelloSetting", "Hello", "settings"


def stage(case, app, name, arm):
    app.mkdir()
    issue = name == "Shelf"
    pin, _ = PINS["both" if issue else "stock"]
    prefix = "host/macos/tests/menus/shelf" if issue else "apps/hello"
    for file in ("app.contract", "app.json"):
        raw = sp.check_output(["git", "show", f"{pin}:{prefix}/{file}"], cwd=ROOT)
        if issue and file == "app.json":
            record(app/file, settings(raw, arm))
        elif case == "UnusedHelloSetting" and file == "app.json":
            manifest = json.loads(raw)
            host = manifest.setdefault("host", {}).setdefault("macos", {})
            host.setdefault("window", {})["named"] = named_size()
            record(app/file, manifest)
        else:
            if case in ("NoNamedLink", "UnusedSetting") and file == "app.contract":
                target = b' target="settings"'
                assert raw.count(target) == 1
                raw = raw.replace(target, b"")
            (app/file).write_bytes(raw)


def keep(app, dest, name):
    bundle, = (app / ".exact/build/macos").glob("*.app")
    assert bundle.stem == name and bundle.resolve(strict=True) == bundle
    info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
    assert info["CFBundleIdentifier"] == {"Shelf":"org.example.shelf", "Hello":"com.exact.hello"}[name]
    exe = bundle / "Contents/MacOS" / info["CFBundleExecutable"]
    assert exe.resolve(strict=True).parent == bundle / "Contents/MacOS"
    cmd("codesign", "--verify", "--strict", bundle)
    files = {}
    for file in sorted(bundle.rglob("*")):
        assert not file.is_symlink()
        if file.is_file():
            files[str(file.relative_to(bundle))] = digest(file)
    record(dest/"mac.json", dict(
        info=info, files=files, bytes=exe.stat().st_size, uuid=cmd("dwarfdump", "--uuid", exe)))
    (dest/"segments").write_text(cmd("size", "-m", exe))
    cmd("ditto", "-c", "-k", "--keepParent", bundle, dest/"signed.zip")


def main(arm, examples=None):
    folder = OUT / arm
    folder.mkdir()
    git("checkout", "-q", "--detach", PINS[arm][0])
    check(arm)
    exact = ROOT / "target/debug/exact"
    logged(arm, folder, "cli", ROOT, "cargo", "build", "--locked", "-p", "exact-cli", "--bin", "exact")
    errors = {}
    for case, name, options in (cases(arm) if examples is None else examples):
        dest = folder / case
        dest.mkdir()
        app = TEMP / ("issue-" + name)
        stage(case, app, name, options)
        before = {f.name: digest(f) for f in app.iterdir()}
        manifest = json.loads((app/"app.json").read_bytes())
        record(dest/"inputs.json", dict(files=before, manifest=manifest, cli=digest(exact)))
        try:
            logged(arm, dest, "check", app, exact, "check", "macos", "--strict", "--json")
        except sp.CalledProcessError:
            errors[case+" check"] = traceback.format_exc()
        try:
            logged(arm, dest, "build", app, exact, "build", "macos", "--release", "--json")
            keep(app, dest, name)
            assert all(digest(app/file) == expected for file, expected in before.items())
        except Exception:
            errors[case+" build"] = traceback.format_exc()
        finally:
            parked = TEMP / (arm + "-" + case)
            assert not parked.exists()
            app.rename(parked)
    record(folder/"errors.json", errors)
    assert not errors, errors
    check(arm)


if __name__ == "__main__":
    main(sys.argv[1])
