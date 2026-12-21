"""Keep the release app exactly as the compiler signed it."""
import traceback, gzip, hashlib, json, os, plistlib, re, shutil, subprocess, tarfile, time
from pathlib import Path

SDK = Path(os.environ["GITHUB_WORKSPACE"]).resolve()
TEMP = Path(os.environ["RUNNER_TEMP"]).resolve()
APP, OUT = TEMP/"press-cost", TEMP/"results"

def record(name, obj):
    with (OUT/(name+".json")).open("x") as f:
        json.dump(obj, f, indent=2)

def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for part in iter(lambda: f.read(1<<20), b""):
            h.update(part)
    return h.hexdigest()

def run(name, *args, cwd=SDK):
    args = list(map(str, args))
    start = time.monotonic()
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
        raise RuntimeError(f"{name} exited {p.returncode}")
    return p.stdout

def prepare():
    source = run("sdk", "git", "show", "-s", "--format=%H %T").decode().split()
    assert source == [os.environ["PRODUCT"], os.environ["TREE"]]
    inputs = {f.name:sha(f) for f in APP.glob("app.*")}
    assert set(inputs) == {"app.contract", "app.test.contract", "app.json"}
    assert not run("at-start", "git", "status", "--porcelain", "-uall")
    run("rust", "rustup", "toolchain", "install", "1.100.1", "--profile", "minimal",
        "--no-self-update", "--component", "rust-src", "--component", "llvm-tools",
        "--target", "wasm32-unknown-unknown", "--target", "aarch64-apple-ios-sim")
    run("architecture", "uname", "-a")
    run("host", "sw_vers")
    run("xcode", "xcodebuild", "-version")
    run("simulator-sdk", "xcrun", "-sdk", "iphonesimulator", "--show-sdk-version")
    run("rustc", "rustc", "-Vv")
    run("fetch", "cargo", "fetch", "--locked")
    run("metadata", "cargo", "metadata", "--locked", "--offline", "--format-version", "1")
    run("tools", "cargo", "build", "--locked", "--release", "-p", "exact-cli", "-p", "exact-apple-tool")
    cli, apple = (SDK/"target/release"/f for f in ("exact", "exact-apple-tool"))
    record("tools-built", {str(p):sha(p) for p in (cli,apple)})
    run("check", cli, "check", "ios", cwd=APP)
    run("test", cli, "test", cwd=APP)
    run("catalogue", apple, "prebuild", "simulator")
    return dict(sdk=source, inputs=inputs), cli, apple

def build(style, source, inputs, cli, apple):
    assert inputs == {f.name:sha(f) for f in APP.glob("app.*")}
    if style == "core":
        receipt = run("link", apple, "build", "simulator", "--app", APP/"app.contract", "core", "--manifest-id")
        envelope = json.loads(receipt)
        assert envelope["verdict"] == "pass" and envelope["exit_code"] == 0
        product = envelope["result"]
        bundle = (SDK/product["bundle"]).resolve()
        assert bundle.is_relative_to(SDK) or bundle.is_relative_to(TEMP)
    else:
        assert style == "stamp"
        pack = TEMP/"ios-host"
        run("pack", apple, "pack-dev-sim", pack)
        receipt = run("stamp", cli, "build", "ios", "--sdk", "simulator", "--host-pack", pack, "--json", cwd=APP)
        json.loads(receipt)
        bundle, = (APP/".exact/build").rglob("*.app")
        product = None
    assert not run("at-end", "git", "status", "--porcelain", "-uall")
    assert inputs == {f.name:sha(f) for f in APP.glob("app.*")}
    return dict(sdk=source, style=style, inputs=inputs, product=product, **seal(bundle, product))

def inventory(bundle):
    files = {}
    for f in sorted(bundle.rglob("*")):
        if f.is_symlink():
            raise ValueError(f"Unexpected link in {bundle.name}")
        if f.is_dir(): continue
        assert f.is_file()
        stat = f.stat()
        files[f.relative_to(bundle).as_posix()] = dict(
            size=stat.st_size, sha256=sha(f), mode=stat.st_mode & 0o777)
    return files

def seal(bundle, product):
    assert re.fullmatch(r"[a-zA-Z0-9 _-]+\.app", bundle.name) and not bundle.is_symlink()
    files = inventory(bundle)
    info = plistlib.loads((bundle/"Info.plist").read_bytes())
    name, ident = info["CFBundleExecutable"], info["CFBundleIdentifier"]
    assert ident == json.loads((APP/"app.json").read_bytes())["app"]["id"]
    assert name in files and "/" not in name and files[name]["mode"] & 0o111
    exe = bundle/name
    if product:
        assert product["identifier"] == ident and (SDK/product["executable"]).resolve() == exe
        assert files[name]["size"] == product["executable_bytes"]
        link = bundle.parent/"link.map"
        with gzip.open(OUT/"link.map.gz", "xb") as f, link.open("rb") as src:
            shutil.copyfileobj(src, f)

    assert "arm64" in run("slices", "xcrun", "lipo", "-archs", exe).decode().split()
    target = run("platform", "xcrun", "vtool", "-arch", "arm64", "-show-build", exe)
    assert b"IOSSIMULATOR" in target
    run("uuid", "xcrun", "dwarfdump", "--uuid", exe)
    run("signature", "codesign", "-d", "-vv", bundle)
    run("verify", "codesign", "--verify", "--deep", "--strict", bundle)
    archive = OUT/"app.tar.gz"
    def clean(entry):
        assert entry.isdir() or entry.isfile()
        entry.uid = entry.gid = 0
        entry.gname = entry.uname = ""
        return entry
    with tarfile.open(archive, "x:gz", dereference=True) as f:
        f.add(bundle, arcname=bundle.name, filter=clean)
    assert inventory(bundle) == files
    return dict(contents=files, bundle=bundle.name, identifier=ident, executable=name, archive=sha(archive))

if __name__ == "__main__":
    facts, cli, apple = prepare()
    record("prepared", facts)
    shared, results = APP, OUT
    errors = {}
    for style in ("core", "stamp"):
        APP, OUT = TEMP/style/"press-cost", results/style
        APP.mkdir(parents=True)
        OUT.mkdir()
        for name in facts["inputs"]: shutil.copyfile(shared/name, APP/name)
        try:
            record("sealed", build(style, facts["sdk"], facts["inputs"], cli, apple))
        except Exception as e:
            errors[style] = type(e).__name__ + ": " + str(e)
            (OUT/"stopped.txt").write_text(traceback.format_exc())
    OUT = results
    record("errors", errors)
    if errors: raise SystemExit("See errors.json.")
