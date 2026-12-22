"""Compare the scroll frame with the safe guide after a real push."""
import traceback, gzip, hashlib, json, os, plistlib, re, shutil, subprocess, tarfile, time
from pathlib import Path

SDK = Path(os.environ["GITHUB_WORKSPACE"]).resolve()
TEMP = Path(os.environ["RUNNER_TEMP"]).resolve()
OUT = TEMP/"results"

def record(name, obj):
    with (OUT/(name+".json")).open("x") as f:
        json.dump(obj, f, indent=2)

def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for part in iter(lambda: f.read(1<<20), b""):
            h.update(part)
    return h.hexdigest()

def run(name, *args, cwd=None, expect=(0,)):
    args = list(map(str, args))
    start = time.monotonic()
    cwd = cwd or SDK
    p = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True)
    record(name, dict(argv=args, cwd=str(cwd), start=start, end=time.monotonic(), code=p.returncode))
    for stream in ("stdout", "stderr"):
        with gzip.open(OUT/f"{name}.{stream}.gz", "xb") as f:
            f.write(getattr(p, stream))
    if p.returncode:
        if (p.returncode < 0 or p.returncode == 137 or re.search(rb"Killed|SIGKILL", p.stderr)) and shutil.which("santactl"):
            exe = str(Path(shutil.which(args[0]) or args[0]).resolve())
            paths = {exe}
            for killed in re.findall(rb"didn't exit successfully: .(/[^ \n]+)", p.stderr):
                child = Path(os.fsdecode(killed)).resolve()
                if child.is_file() and os.access(child, os.X_OK): paths.add(str(child))
            with (OUT/f"{name}.santa").open("xb") as f:
                for path in sorted(paths):
                    subprocess.run(["santactl", "fileinfo", "--key", "Rule", path], stdout=f, stderr=f)
                    match = json.dumps(path)
                    subprocess.run(["log", "show", "--last", "5m", "--style", "compact", "--predicate",
                                    f'process BEGINSWITH[c] "santa" AND eventMessage CONTAINS {match}'],
                                   stdout=f, stderr=f)
            raise SystemExit(f"{name} was killed. See {name}.santa.")
    if p.returncode not in expect:
        raise RuntimeError(f"{name} exited {p.returncode}")
    return p.stdout


def supported(pin, runtimes):
    matches = [r for r in runtimes if r["identifier"] == pin["runtime"] and r["isAvailable"]]
    if not matches:
        return None
    if len(matches) != 1:
        builds = ", ".join(r["buildversion"] for r in matches)
        raise SystemExit(f"CoreSimulator lists several runtimes under the same ID ({builds}).")
    rt = matches[0]
    phone, = [d for d in rt["supportedDeviceTypes"] if d["identifier"] == pin["device_type"]]
    return dict(version=rt["version"], build=rt["buildversion"], runtime=rt["identifier"], phone=phone)

def ready(release):
    if os.environ["RUNNER_ENVIRONMENT"] != "github-hosted":
        raise SystemExit("This test installs an Apple runtime on a fresh GitHub-hosted Mac.")
    commands = [("sw", "sw_vers"), ("disk", "df", "-h", "/"), ("arch", "uname", "-m"),
                ("xcode", "xcodebuild", "-version"), ("ios", "xcrun", "-sdk", "iphonesimulator", "--show-sdk-version")]
    mac = {label: run(label, *cmd).decode().strip() for label,*cmd in commands}
    assert mac["arch"] == "arm64" and mac["xcode"].startswith("Xcode 27.2\n") and mac["ios"].startswith("27.")
    pin = json.loads((SDK/"apple/tool/simulator-pin.json").read_bytes())
    version = pin["runtime"].split(".iOS-")[1].replace("-", ".")

    def available(name):
        listing = json.loads(run(name, "xcrun", "simctl", "list", "runtimes", "-j"))
        return supported(pin, listing["runtimes"])

    build = release.get("build")
    assert release["version"] == version
    wanted = f"iOS {version} ({build})" if build else f"iOS {version}"
    print(f"Looking for {wanted}", flush=True)

    def fits(runtime):
        return runtime and runtime["version"] == version and (build is None or runtime["build"] == build)

    runtime = available("installed")
    requests = [(key, arch) for key in ((build, version) if build else (version,))
                for arch in release["variants"]]
    for key, arch in requests:
        if fits(runtime):
            break
        label = f"download-{key}-{arch}"
        print(f"Asking Xcode for {key} ({arch})", flush=True)
        run(label, "xcodebuild", "-downloadPlatform", "iOS", "-buildVersion", key,
            "-architectureVariant", arch, expect=(0,70))
        if json.loads((OUT/(label+".json")).read_bytes())["code"] == 70:
            error = gzip.decompress((OUT/(label+".stderr.gz")).read_bytes()).decode().strip()
            if not error.endswith(" is not available for download."):
                raise SystemExit(f"Xcode could not install {wanted}. See {label}.stderr.gz.")
            print(error, flush=True)
            continue
        for i in range(24):
            runtime = available(f"{label}-catalog-{i}")
            if fits(runtime):
                break
            time.sleep(5)
    if not fits(runtime):
        found = runtime["build"] if runtime else "no runtime"
        raise SystemExit(f"Requested {wanted}. Xcode supplied {found}.")
    record("selected", dict(mac=mac, runtime=runtime))
    print(f"Using {runtime['phone']['name']}, iOS {version} ({runtime['build']})", flush=True)
    return pin

def one_test(name, output, should_pass):
    result = "ok. 1 passed; 0 failed" if should_pass else "FAILED. 0 passed; 1 failed"
    assert f"test result: {result}; 0 ignored" in output
    assert f"test {name} ... " in output

def page(evidence):
    cold, edit, home, detail = evidence["walk"]
    assert [s["url"] for s in (cold, edit, home, detail)] == ["/", "/edit", "/", "/detail"]
    assert home["stack"]["barHidden"] is True and home["hits"]["Detail"] == "Detail"
    assert detail["stack"]["barHidden"] is False and detail["hits"]["Return home"] == "Return home"
    guide, port = detail["stack"]["contentFrame"], detail["contentScroll"]["frame"]
    for frame in (port, guide):
        assert len(frame) == 4 and all(type(x) in {int,float} for x in frame) and min(frame[2:]) > 0
    delta = [p - g for p,g in zip(port,guide)]
    print(f"Scroll frame {port}, page guide {guide}", flush=True)
    record("page", dict(scroll=port, guide=guide, delta=delta))
    return delta

def check_detail(passed, delta, log):
    if passed:
        assert delta == [0,0,0,0]
        return
    path = Path("apple/tool/tests/navigation/painted_repairs.rs")
    lines = (SDK/path).read_text().splitlines()
    line, = [i for i,s in enumerate(lines,1) if 'assert_eq!(detail["contentScroll"]["frame"], *guide,' in s]
    panic, = re.findall(r"panicked at ([^:\n]+):(\d+):\d+:\nassertion .left == right. failed", log)
    file, number = panic
    assert file.endswith(str(path.relative_to("apple/tool"))) and int(number) == line
    assert delta[:3] == [0,0,0] and delta[3] > 0

def cargo(target, name, *flags):
    return ["cargo", "test", "--locked", "--offline", "-p", "exact-apple-tool", "--test", target,
            "--", "--ignored", "--exact", name, "--test-threads=1", *flags]

def walks():
    return {f for f in (SDK/"target/skelios/evidence").glob("phase-*.json")
            if re.fullmatch(r"phase-\d+\.json", f.name)}

def judge(target, name, fit, should_pass):
    listing = run("list", *cargo(target, name, "--list")).decode()
    entries = [s for s in listing.splitlines() if s.endswith(": test")]
    if entries != [name + ": test"]:
        raise RuntimeError(f"{target} did not list {name}")

    earlier = walks()
    captured = {}
    try:
        run("test", *cargo(target, name, "--nocapture"), expect=(0,) if should_pass else (101,))
    finally:
        for f in sorted(walks() - earlier):
            assert f.resolve() == f and f.stat().st_size < (64<<20)
            with f.open("rb") as source, gzip.open(OUT/(f.name+".gz"), "xb") as copy:
                shutil.copyfileobj(source, copy)
            captured[f] = sha(f)
        record("walks", {f.name:h for f,h in captured.items()})

    text, err = [gzip.decompress((OUT/f"test.{stream}.gz").read_bytes()).decode()
                 for stream in ("stdout","stderr")]
    one_test(name, text, should_pass)
    if fit:
        walk, = captured
        delta = page(json.loads(walk.read_bytes()))
        check_detail(should_pass, delta, err)

def checkout(spec):
    expected = [spec[k] for k in ("pin","tree","parent")]
    source = run("source", "git", "show", "-s", "--format=%H %T %P").decode().split()
    assert source == expected and not run("clean", "git", "status", "--porcelain", "-uall")
    record("source-pin", spec)

def main(which):
    global SDK, OUT
    spec = json.loads(Path(__file__).with_name("tests.json").read_bytes())
    suite = os.environ["SUITE"]
    OUT = TEMP/"results"/which
    OUT.mkdir(parents=True)
    if which == "setup":
        checkout(spec["after"])
        if "EXACT_TOOLCHAIN_ROOT" in os.environ or "EXACT_TEST_BOOTED_SIMULATOR" in os.environ:
            raise SystemExit("These judges must use the local checkout and create their own simulators.")
        record("pin", ready(spec["runtime"]))
        run("rust", "rustup", "toolchain", "install", "1.100.1", "--profile", "minimal", "--no-self-update",
            "--component", "rust-src", "--component", "llvm-tools", "--target", "wasm32-unknown-unknown",
            "--target", "aarch64-apple-ios-sim")
        run("fetch", "cargo", "fetch", "--locked")
        return

    if which == "before":
        assert suite == "fit"
        run("red", "git", "worktree", "add", "--quiet", "--detach", TEMP/"before", spec["before"]["pin"])
        SDK = TEMP/"before"
    os.environ["EXACT_ROOT"] = str(SDK)
    checkout(spec[which])
    run("rustc", "rustc", "-Vv")
    pin = json.loads((TEMP/"results/setup/pin.json").read_bytes())
    assert pin == json.loads((SDK/"apple/tool/simulator-pin.json").read_bytes())

    logs, errors = OUT, []
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as table:
        print(f"\n### {suite.title()} at {spec[which]['pin'][:8]}\n\n| Test | Result |\n| --- | --- |", file=table)
        for target, name in spec["tests"][suite]:
            OUT = logs/name.split("::")[-1]
            OUT.mkdir()
            print(f"Checking {name}", flush=True)
            try:
                judge(target, name, suite=="fit", which=="after")
                outcome = "Bounds mismatch as expected" if which=="before" else "Passed"
            except Exception:
                (OUT/"error.txt").write_text(traceback.format_exc())
                outcome = "Could not verify"
                errors.append(name)
            print(f"{name} • {outcome}", flush=True)
            print(f"| {name} | {outcome} |", file=table, flush=True)
            if run("unchanged", "git", "status", "--porcelain", "-uall"):
                raise SystemExit("The judge changed source files.")
    OUT = logs
    record("unverified", errors)
    if errors:
        raise SystemExit(f"See error.txt for {', '.join(errors)}.")

if __name__ == "__main__":
    import sys
    main(sys.argv[1])
