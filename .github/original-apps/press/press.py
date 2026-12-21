"""Try the reporter’s Delete and its plain tap control on intact signed releases."""
import json, os, plistlib, stat, sys, time, zipfile
from io import BytesIO
from pathlib import Path
import check
from check import CTL, HERE, RESULTS, device_name, gestures, iphone, prepare_gestures, run, write
from paired import WINDOW, build, host_window, viewer
from watch import fold_cover, hinge_tool, sha, verify_installed

root = Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
pins = json.loads((HERE/"releases.json").read_bytes())
arm = os.environ["ARM"]


def stage(artifact):
    size = pins["archive"]
    data = artifact.read_bytes()
    assert len(data) == size["bytes"] and sha(data) == size["sha256"]
    apps = {}
    with zipfile.ZipFile(BytesIO(data)) as archive:
        assert archive.read("recipe").decode().split()[0] == pins["recipe"]
        for case in ("empty", "tap"):
            prefix = f"{arm}/{case}"
            def receipt(n): return json.loads(archive.read(prefix+"/"+n+".json"))
            assert receipt("before") == receipt("after") == dict(base=pins["base"], tree=pins["trees"][arm])
            expected = pins["apps"][prefix]
            assert expected == receipt("bundle")
            payload = archive.read(prefix+"/Hello.zip")
            app = root/"apps"/prefix/"Hello.app"
            with zipfile.ZipFile(BytesIO(payload)) as z:
                entries = [m.filename for m in z.infolist() if not m.is_dir()]
                assert sorted(entries) == sorted("Hello.app/"+k for k in expected)
                for name, digest in expected.items():
                    meta = z.getinfo("Hello.app/"+name)
                    assert stat.S_ISREG(meta.external_attr >> 16) and meta.file_size < 100_000_000
                    path = app/name
                    assert path.resolve().is_relative_to(app) and str(path) == str(path.resolve())
                    path.parent.mkdir(parents=True, exist_ok=True)
                    with path.open("xb") as f: f.write(z.read(meta))
                    path.chmod(0o755 if name == "Hello" else 0o644)
                    assert sha(path.read_bytes()) == digest
            plist = plistlib.loads((app/"Info.plist").read_bytes())
            ident = f"org.exact.skeleton.{case}-core.release"
            assert (plist["CFBundleIdentifier"], plist["CFBundleExecutable"]) == (ident, "Hello")
            apps[case] = dict(bundle=ident, path=str(app), zip=sha(payload))
    return apps


def setup():
    apps = stage(root/"releases-row.zip")
    for entry in apps.values(): run("codesign", "--verify", "--strict", entry["path"])
    build()
    prepare_gestures()
    hinge = hinge_tool()
    write(RESULTS/"ready.json", dict(
        arm=arm, tree=pins["trees"][arm], apps=apps, hinge=str(hinge),
        tools={str(p): sha(p.read_bytes()) for p in (WINDOW, hinge)}))


def clock():
    return [time.monotonic(), time.time(), time.monotonic()]


def go(row):
    ready = json.loads((RESULTS/"ready.json").read_bytes())
    assert ready["arm"] == arm and ready["tree"] == pins["trees"][arm]
    hinge = Path(ready["hinge"])
    assert ready["tools"] == {str(p): sha(p.read_bytes()) for p in (WINDOW, hinge)}
    case = {"Delete": "empty", "Tap": "tap"}[row]
    app = Path(ready["apps"][case]["path"])
    ident = ready["apps"][case]["bundle"]
    expected = pins["apps"][f"{arm}/{case}"]
    out = RESULTS/row
    out.mkdir()
    frames = out/"frames"
    frames.mkdir()
    check.RESULTS = out
    with iphone(row, "27.1", "iPhone-Duo") as device:
        bundle = viewer(device, out)
        flags = fold_cover(device, out, hinge)
        run(*CTL, "install", device, app)
        try:
            before = verify_installed(device, app, ident)
            assert before == expected
            write(frames/"visit.json", dict(files=before, started=clock(), flags=flags))
            try:
                with host_window(device_name(), frames, bundle):
                    gestures(device, flags, folder=frames, only=[row], film=False,
                             drive=lambda *a, **kw: run(*a, **kw, timeout=480))
            finally:
                after = verify_installed(device, app, ident)
                write(frames/"finished.json", dict(files=after, ended=clock()))
                assert after == before
        finally:
            run(*CTL, "uninstall", device, ident)
    recording = json.loads((frames/"capture.json").read_bytes())
    assert recording.get("ready") and recording["bytes_match"] and not recording["skipped"], recording


if __name__ == "__main__":
    assert arm in pins["trees"]
    {"setup": setup, "visit": go}[sys.argv[1]](*sys.argv[2:])
