"""Film #5152 on the open Duo. This test never edits an Exact app."""
from contextlib import contextmanager
import hashlib, json, plistlib, re, shutil, signal, struct, subprocess as sp, tarfile, time, traceback, uuid
from pathlib import Path
from receipts import logged, read, sha, write

SIM = ("xcrun", "simctl")
HERE = Path(__file__).resolve().parent
PHONE = "com.apple.CoreSimulator.SimDeviceType.iPhone-Duo"
ID = "com.example.rail"
GAUGE_ID = "org.example.measureturn"


def digest(files):
    return hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def tree(bundle):
    files = {}
    for p in bundle.rglob("*"):
        assert not p.is_symlink(), p
        if p.is_file():
            files[p.relative_to(bundle).as_posix()] = sha(p)
    return digest(files)


def unpack(source, target, ident):
    seal = json.loads((source / "sealed.json").read_bytes())
    archive = source / "app.tar.gz"
    assert seal["archive"] == sha(archive)
    name = seal["bundle"]
    assert re.fullmatch(r"[\w -]+\.app", name)
    app = target / name
    app.mkdir(parents=True)
    files = dict(seal["contents"])
    with tarfile.open(archive) as tar:
        for member in tar:
            if member.isdir():
                continue
            rel = Path(member.name).relative_to(name)
            entry = files.pop(rel.as_posix())
            assert member.isfile() and ".." not in rel.parts
            assert member.size == entry["size"] and member.mode == entry["mode"] < 0o1000
            path = app / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            with tar.extractfile(member) as f, path.open("xb") as out:
                shutil.copyfileobj(f, out)
            assert sha(path) == entry["sha256"], rel
            path.chmod(member.mode)
    assert not files
    info = plistlib.loads((app / "Info.plist").read_bytes())
    assert info["CFBundleIdentifier"] == seal["identifier"] == ident
    assert info["CFBundleExecutable"] == seal["executable"]
    return app


def runtime(pins, out):
    sims = json.loads(read(*SIM, "list", "runtimes", "-j"))
    write(out / "installed.json", sims)
    rid, = (r["identifier"] for r in sims["runtimes"] if r["isAvailable"]
            and all(r[k] == v for k, v in pins["runtime"].items())
            and any(d["identifier"] == PHONE for d in r["supportedDeviceTypes"]))
    return rid


def displays(message):
    sizes = re.findall(r"(--display=\d+)\s+[^\n]*?\b(\d+)x(\d+)\b", message)
    cover, inner = sorted((sorted([int(w), int(h)]), flag) for flag, w, h in sizes)
    assert cover[0] == [1398, 2034] and inner[0] == [2007, 2853] and cover[1] != inner[1]
    return inner[1]


@contextmanager
def opened(udid, helper, out):
    hinge = [*SIM, "spawn", udid, helper]
    def run(name, *args):
        path = out / f"hinge-{name}.log"
        logged(path, *hinge, *args, timeout=180)
        return path.read_text().splitlines()

    def angle(name):
        lines = run(name, "angle")
        degrees, = [float(s) for s in lines if re.fullmatch(r"-?[0-9]+(?:[.][0-9]+)?", s)]
        write(out / f"{name}.json", dict(udid=udid, degrees=degrees))
        assert 0 <= degrees <= 180, degrees
        return abs(degrees - 180) < 1

    if not angle("before"):
        run("fold", "fold", "180")
    run("portrait", "orient", "portrait")
    assert angle("opened")
    shot = out / "home.png"
    cmd = [*SIM, "io", udid, "screenshot"]
    probe = sp.run([*cmd, shot], capture_output=True, text=True, timeout=120)
    flags = [displays(probe.stderr)] if probe.returncode else []
    if flags:
        read(*cmd, *flags, shot)
    pixels = shot.read_bytes()
    assert pixels[:8] == b"\x89PNG\r\n\x1a\n" and pixels[12:16] == b"IHDR"
    w, h = struct.unpack_from(">II", pixels, 16)
    write(out / "panel.json", dict(response=probe.stderr, flags=flags, w=w, h=h))
    assert sorted([w, h]) == [2007, 2853]
    try:
        yield flags
    finally:
        assert angle("at-end")


def turn_app():
    app = HERE / "Turn.app"
    app.mkdir()
    scene = dict(UIApplicationSupportsMultipleScenes=False, UISceneConfigurations=dict(UIWindowSceneSessionRoleApplication=[
        dict(UISceneConfigurationName="Default", UISceneDelegateClassName="Turn.Scene")]))
    info = dict(CFBundleExecutable="Turn", CFBundleIdentifier=GAUGE_ID,
                CFBundleName="Turn", CFBundlePackageType="APPL", CFBundleVersion="1", MinimumOSVersion="18.0",
                CFBundleSupportedPlatforms=["iPhoneSimulator"], UIDeviceFamily=[1, 2], LSRequiresIPhoneOS=True,
                UILaunchScreen={}, UIApplicationSceneManifest=scene)
    (app / "Info.plist").write_bytes(plistlib.dumps(info))
    read("xcrun", "--sdk", "iphonesimulator", "swiftc", "-parse-as-library", "-module-name", "Turn",
         "-target", "arm64-apple-ios18.0-simulator", HERE / "Turn.swift", "-o", app / "Turn")
    read("codesign", "--force", "--sign", "-", app)
    return app


@contextmanager
def record(udid, flags, out):
    movie = out / "visit.mp4"
    command = [*SIM, "io", udid, "recordVideo", "--codec", "h264", *flags, str(movie)]
    with (out / "record.log").open("xb") as log:
        started = time.time()
        p = sp.Popen(command, stdout=log, stderr=sp.STDOUT)
        try:
            try:
                p.wait(timeout=2)
                raise RuntimeError("Recorder stopped before launch")
            except sp.TimeoutExpired:
                pass
            yield
        finally:
            if p.poll() is None:
                p.send_signal(signal.SIGINT)
                try:
                    p.wait(timeout=30)
                except sp.TimeoutExpired:
                    p.kill()
                    p.wait()
            write(out / "movie.json", dict(command=command, start=started, end=time.time(),
                  exit=p.returncode, video=sha(movie) if movie.is_file() else None))
    assert movie.stat().st_size > 0


def devices():
    return json.loads(sp.check_output([*SIM, "list", "devices", "-j"], timeout=300))["devices"]


@contextmanager
def fresh_phone(out, runtime, used, template=None):
    out.mkdir()
    name = "Rail-" + uuid.uuid4().hex[:12] + "-" + out.name
    args = ["clone", template, name] if template else ["create", name, PHONE, runtime]
    udid = sp.check_output([*SIM, *args], timeout=300).decode().strip()
    ident = uuid.UUID(udid)
    if ident in used:
        raise RuntimeError("simctl returned a device which already existed")
    used.add(ident)
    unit, = [d for d in devices()[runtime] if d["udid"] == udid]
    assert unit["name"] == name and unit["deviceTypeIdentifier"] == PHONE
    try:
        write(out / "device.json", dict(device=unit, source=template))
        assert unit["state"] == "Shutdown"
        # Let the official runtime finish migrating once. A clone of the
        # shut-down template gives each product a fresh, bootable phone.
        logged(out / "boot.log", *SIM, "bootstatus", udid, "-b",
               timeout=1200 if template is None else 600)
        yield udid
    finally:
        logged(out / "delete.log", *SIM, "delete", udid, timeout=300)


def install(udid, app, gauge, out):
    checked = {}
    for source, ident in ((gauge, GAUGE_ID), (app, ID)):
        logged(out / f"install-{source.stem}.log", *SIM, "install", udid, source, timeout=300)
        path = Path(read(*SIM, "get_app_container", udid, ident, "app")).resolve()
        read("codesign", "--verify", "--deep", "--strict", path)
        checked[ident] = dict(path=str(path), expected=tree(source), got=tree(path))
    write(out / "installed.json", dict(simulator=udid, bundles=checked))
    assert all(b["expected"] == b["got"] for b in checked.values()), checked


def test(udid, common, out):
    result = HERE / f"{out.parent.name}-{out.name}.xcresult"
    try:
        logged(out / "tests.log", *common, "-destination", f"id={udid}", "-resultBundlePath",
               result, "test-without-building", timeout=900)
    finally:
        if result.exists():
            read("ditto", "-c", "-k", "--keepParent", result, out / "result.zip")
            logged(out / "export.log", "xcrun", "xcresulttool", "export", "attachments",
                   "--path", result, "--output-path", out / "pictures", timeout=120)


def signed_hinge(out):
    source = Path("scripts/duo/hinge_helper.m").resolve()
    helper = HERE / "hinge"
    assert not helper.exists() and not helper.is_symlink()
    clang = ["xcrun", "-sdk", "iphonesimulator", "clang", "-arch", "arm64",
             "-mios-simulator-version-min=17.0", "-O2", "-fobjc-arc", "-DEXACT_AGENT"]
    frameworks = "-framework CoreMotion -framework Foundation -framework IOKit -framework CoreFoundation"
    obj = HERE / "tilt.o"
    logged(out / "tilt.log", *clang, "-c", HERE / "Tilt.m", "-I", source.parent, "-o", obj, timeout=180)
    logged(out / "hinge.log", *clang, *frameworks.split(), "-o", helper, source, timeout=180)
    logged(out / "hinge-sign.log", "codesign", "-f", "-s", "-", helper, timeout=60)
    logged(out / "hinge-check.log", "codesign", "--verify", "--strict", helper, timeout=60)
    return helper, obj, f'OTHER_LDFLAGS=$(inherited) "{obj}" {frameworks}'


def aim_at_inner_panel(out):
    touch = Path("host/apple/touches.swift")
    code = touch.read_text()
    start = code.index("\nenum Synthesizer {") + 1
    screens = code.index("\nenum Displays {", start)
    end = code.index("\n}", screens) + 2
    drive = HERE / "Observe.swift"
    write(out / "gesture.json", dict(file=str(touch), repo=sha(touch), test=sha(drive)))
    with drive.open("a") as f:
        f.write("\n" + code[start:end] + "\n")


def main():
    out = HERE.parent / "cold-results"
    out.mkdir()
    pins = json.loads((HERE / "pins.json").read_text())
    visits = pins["order"]
    hinge = read("git", "log", "-1", "--format=%H %T")
    assert hinge.split() == pins["hinge"]
    helper, obj, link = signed_hinge(out)
    swift = sorted(HERE.glob("*.swift"))
    sources = {p.name: sha(p) for p in HERE.iterdir() if p.suffix in {".py", ".swift", ".m", ".h"}}
    logged(out / "format.log", "xcrun", "swift-format", "format", "-i", *swift, timeout=60)
    logged(out / "lint.log", "xcrun", "swift-format", "lint", "--strict", *swift, timeout=60)
    aim_at_inner_panel(out)
    for src in swift:
        shutil.copyfile(src, out / src.name)
    write(out / "plan.json", dict(pins=pins, recipe=(HERE / "recipe").read_text().strip(),
          hingeTool=sha(helper), rotation=sha(obj), sources=sources, compiled={p.name: sha(p) for p in swift},
          mac=read("sw_vers"), arch=read("uname", "-m"), xcode=read("xcodebuild", "-version"),
          free=shutil.disk_usage(HERE).free))
    release = HERE / "products"
    assert tree(release) == pins["contents"]
    for key in ("recipe", "product", "signer"):
        assert (release / key).read_text().split() == pins[key]
    apps = {}
    for arm in sorted(set(visits.values())):
        apps[arm] = unpack(release / arm, HERE / arm, ID)
        logged(out / (arm + "-signature.log"), "codesign", "--verify", "--deep", "--strict",
               apps[arm], timeout=60)
    gauge = turn_app()
    common = ["xcodebuild", "-project", HERE / "Observe.xcodeproj", "-scheme", "Observe",
              "-derivedDataPath", HERE / "tests", "-jobs", "1", "-parallel-testing-enabled", "NO",
              "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO", link,
              f"SWIFT_OBJC_BRIDGING_HEADER={HERE / 'Tilt.h'}"]
    logged(out / "compile.log", *common, "-destination", "generic/platform=iOS Simulator",
           "build-for-testing", timeout=300)
    rid = runtime(pins, out)
    used = {uuid.UUID(d["udid"]) for group in devices().values() for d in group}
    failures = []
    with fresh_phone(out / "template", rid, used) as template:
        logged(out / "shutdown.log", *SIM, "shutdown", template, timeout=300)
        for name, arm in visits.items():
            for attempt in ("", "-retry"):
                label = name + attempt
                folder = out / label
                testing = False
                print(label, flush=True)
                try:
                    with fresh_phone(folder, rid, used, template) as udid:
                        install(udid, apps[arm], gauge, folder)
                        first = "-testing:Observe/Observe/testFirstWindow"
                        warm = folder / "warm"
                        warm.mkdir()
                        test(udid, [*common, "-only" + first], warm)
                        with opened(udid, helper, folder) as flags, record(udid, flags, folder):
                            testing = True
                            test(udid, [*common, "-skip" + first], folder)
                except Exception:
                    trace = traceback.format_exc()
                    print(trace, flush=True)
                    (out / (label + "-failed.txt")).write_text(trace)
                    cleanup = folder / "delete.step.json"
                    if attempt or testing or not cleanup.exists() or json.loads(cleanup.read_bytes())["exit"]:
                        failures.append(label)
                        break
                else:
                    break
    write(out / "failures.json", failures)
    assert not failures, failures


if __name__ == "__main__":
    main()
