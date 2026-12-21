"""Run a UI visit on one new simulator and keep each input and result."""
import contextlib, ctypes, hashlib, json, os, plistlib, re, shutil, signal, stat, subprocess as sp
import sys, tarfile, tempfile, time, zipfile
from pathlib import Path

home = Path.cwd()
results = home / "results"
sealed = home / "sealed"
apps = json.loads((home / "kit/apps.json").read_bytes())
case = results

def begin(name):
    assert re.fullmatch(r"[a-z0-9-]+", name)
    global case
    case = results / name
    case.mkdir()

def log(what, **info):
    with (case / "events.jsonl").open("a") as f:
        print(json.dumps(dict(what=what, at=time.time(), uptime=time.monotonic(), **info),
                         ensure_ascii=False), file=f)

def sha(p):
    with p.open("rb") as f: return hashlib.file_digest(f, "sha256").hexdigest()

def run(*args, timeout=120, required=True):
    args = [str(x) for x in args]
    log("start", argv=args)
    print(*args, flush=True)
    p = sp.Popen(args, stdout=sp.PIPE, stderr=sp.PIPE, start_new_session=True)
    try:
        out, err = p.communicate(timeout=timeout)
    except sp.TimeoutExpired:
        log("timeout", argv=args)
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        raise
    text = lambda s: s.decode("utf8", "replace").strip()
    log("end", argv=args, code=p.returncode, stdout=text(out), stderr=text(err))
    if required and p.returncode: raise RuntimeError(text(err or out))
    return text(out)

def sim(*args, **kw): return run("xcrun", "simctl", *args, **kw)

@contextlib.contextmanager
def phone(version, name="iPhone 17"):
    try:
        available = sim("list", "--json", timeout=300)
    except sp.TimeoutExpired:
        log("waiting-for-simulator")
        available = sim("list", "--json", timeout=300)
    inventory = json.loads(available)
    model, = [m for m in inventory["devicetypes"] if m["name"] == name]
    os, = [v for v in inventory["runtimes"] if v["name"] == "iOS " + version and v["isAvailable"]]
    log("phone", model=model, runtime=os, created=True)
    id = sim("create", "Test phone", model["identifier"], os["identifier"], timeout=300)
    assert re.fullmatch("[0-9A-Fa-f-]{36}", id)
    try:
        sim("boot", id, timeout=300)
        sim("bootstatus", id, "-b", timeout=600)
        sim("status_bar", id, "override", "--time", "9:41", timeout=300)
        yield id
    finally:
        sim("shutdown", id, required=False)
        sim("delete", id, timeout=300)

def match(path, info):
    files = {}
    for p in path.rglob("*"):
        assert not p.is_symlink()
        if p.is_file(): files[str(p.relative_to(path))] = sha(p)
    assert files == info["files"], info["id"]
    p = plistlib.loads((path/"Info.plist").read_bytes())
    assert (p["CFBundleIdentifier"], p["CFBundleExecutable"]) == (info["id"], info["exe"])
    run("codesign", "--verify", "--strict", path)
    exe = path / info["exe"]
    assert run("lipo", "-archs", exe) == "arm64"
    assert run("xcrun", "dwarfdump", "--uuid", exe).split()[1].upper() == info["uuid"].upper()
    build = run("xcrun", "vtool", "-show-build", exe)
    assert "platform IOSSIMULATOR" in build

def install(id, name):
    info = apps[name]
    file = sealed / (name + ".zip")
    assert sha(file) == info["zip"]
    with tempfile.TemporaryDirectory() as t, zipfile.ZipFile(file) as z:
        path = Path(t) / info["app"]
        seen = set()
        for item in z.infolist():
            if item.is_dir(): continue
            folder, _, member = item.filename.partition("/")
            assert folder == path.name and member in info["files"] and member not in seen
            seen.add(member)
            assert not stat.S_ISLNK(item.external_attr >> 16)
            dest = path / member
            dest.parent.mkdir(parents=True, exist_ok=True)
            with z.open(item) as src, dest.open("xb") as f: shutil.copyfileobj(src, f)
        (path / info["exe"]).chmod(0o755)
        match(path, info)
        log("install", name=name, app=info)
        sim("install", id, path, timeout=180)
    return info["id"]

def launch(id, name, *args):
    app = apps[name]["id"]
    out = sim("launch", "--terminate-running-process", id, app, *args)
    m = re.fullmatch(re.escape(app) + r": ([0-9]+)", out)
    assert m, out
    pidpath = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidpath
    pidpath.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32]
    buf = ctypes.create_string_buffer(4096)
    assert pidpath(int(m[1]), buf, len(buf)) > 0
    exe = Path(os.fsdecode(buf.value)).resolve(strict=True)
    assert exe.name == apps[name]["exe"]
    assert id in exe.parts
    match(exe.parent, apps[name])
    log("running", name=name, exe=str(exe), hash=sha(exe), pid=int(m[1]))

def shot(id, step):
    file = case / (step + ".png")
    assert not file.exists()
    sim("io", id, "screenshot", "--mask=black", file)
    log("screen", step=step, hash=sha(file))
    return file

@contextlib.contextmanager
def film(id, name):
    file = case / (name + ".mov")
    meter = case / (name + ".log")
    with meter.open("xb") as f:
        cmd = ["xcrun", "simctl", "io", id, "recordVideo", "--codec=h264", file]
        log("record-start", argv=list(map(str,cmd)))
        p = sp.Popen(cmd, stdout=f, stderr=sp.STDOUT)
        try:
            end = time.monotonic() + 20
            while "Recording started" not in meter.read_text() and not (file.exists() and file.stat().st_size):
                if p.poll() is not None or time.monotonic() > end: raise RuntimeError(meter.read_text())
                time.sleep(.1)
            log("recording", name=name)
            yield
        finally:
            p.send_signal(signal.SIGINT)
            try: status = p.wait(timeout=45)
            except sp.TimeoutExpired:
                p.kill()
                p.wait()
                raise
        assert status in (0, 130, -signal.SIGINT) and file.stat().st_size > 1024, meter.read_text()
        log("recorded", name=name, hash=sha(file))

cli = home / "tool/package/bin/agent-device.mjs"

def use_gesture_tool():
    with tarfile.open(sealed / "finger.tgz") as tar:
        for item in tar.getmembers():
            p = Path(item.name)
            assert p.parts[0] == "package" and ".." not in p.parts and (item.isfile() or item.isdir())
        tar.extractall(home / "tool", filter="data")
    run("node", "--version")
    assert "0.22.7" in run("node", cli, "--version")

def gesture(id, *args, required=True):
    return run("node", cli, *args, "--platform", "ios", "--udid", id, required=required, timeout=300)
