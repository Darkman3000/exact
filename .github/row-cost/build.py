"""Measure device bytes and keep the matching simulator builds."""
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
    assert not run("at-start", "git", "status", "--porcelain", "-uall")
    run("rust", "rustup", "toolchain", "install", "1.100.1", "--profile", "minimal",
        "--no-self-update", "--component", "rust-src", "--component", "llvm-tools",
        "--target", "wasm32-unknown-unknown", "--target", "aarch64-apple-ios-sim",
        "--target", "aarch64-apple-ios")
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
    return source, cli, apple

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

def seal(app, platform, bundle, product):
    assert re.fullmatch(r"[a-zA-Z0-9 _&-]+\.app", bundle.name) and not bundle.is_symlink()
    files = inventory(bundle)
    info = plistlib.loads((bundle / "Info.plist").read_bytes())
    name, ident = info["CFBundleExecutable"], info["CFBundleIdentifier"]
    assert ident == json.loads((app / "app.json").read_bytes())["app"]["id"]
    assert name in files and "/" not in name and files[name]["mode"] & 0o111
    exe = bundle / name
    assert product["identifier"] == ident and (SDK / product["executable"]).resolve() == exe
    assert files[name]["size"] == product["executable_bytes"]
    assert product["bundle_bytes"] == sum(f["size"] for f in files.values()) == sum(product["ledger"].values())

    with gzip.open(OUT / "link.map.gz", "xb") as f, (bundle.parent / "link.map").open("rb") as src:
        shutil.copyfileobj(src, f)
    assert run("slices", "xcrun", "lipo", "-archs", exe).split() == [b"arm64"]
    tag = run("platform", "xcrun", "vtool", "-arch", "arm64", "-show-build", exe)
    actual = set(re.findall(rb"(?m)^\s*platform\s+(\w+)", tag))
    assert actual == ({b"IOSSIMULATOR"} if platform == "simulator" else {b"IOS"})
    run("uuid", "xcrun", "dwarfdump", "--uuid", exe)
    run("sections", "xcrun", "size", "-m", exe)
    run("load", "xcrun", "otool", "-l", exe)
    if platform == "simulator":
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

def sample(name):
    if name in {"hello", "shop", "notes"}:
        return SDK / "apps" / name
    if name == "presses":
        return TEMP / "presses"

    app = TEMP / name
    app.mkdir()
    if name == "windowed":
        import sys
        sys.path.insert(0, str(Path(__file__).parent))
        from open_shop import windowed
        for key, source in windowed(TEMP / "presses").items():
            (app / key).write_bytes(source)
        return app

    key = "rooms" if name == "later" else name
    body = Path(__file__).with_name(f"{key}.contract").read_text()
    if name == "later":
        assert body.count("  state pinned") == 1
        delayed = """  state ready = 0
  action accept:
    ready = current
  task rooms when current != ready key=current:
    after(300, accept)
  state pinned"""
        body, count = re.subn(r"if i [^\n]+:", lambda m: m[0].replace("current", "ready"), body)
        assert count == 2
        body = body.replace("  state pinned", delayed)
    (app / "app.contract").write_text(body)
    manifest = dict(app=dict(id="com.example." + name, name="Visit " + name), host=dict(ios={}))
    (app / "app.json").write_text(json.dumps(manifest))
    return app


def build(platform, app, cli, apple, source):
    def inputs():
        return {p.name: sha(p) for p in app.glob("app.*")}

    before = inputs()
    record("inputs", before)
    if app.is_relative_to(SDK):
        run("source", "git", "ls-tree", "-r", "HEAD", "--", app.relative_to(SDK))
    run("check", cli, "check", "ios", cwd=app)
    if "app.test.contract" in before:
        run("test", cli, "test", cwd=app)
    result = json.loads(run("link", apple, "build", platform, "--app", app / "app.contract",
                            "core", "--manifest-id"))
    assert result["verdict"] == "pass" and result["exit_code"] == 0
    product = result["result"]
    bundle = (SDK / product["bundle"]).resolve(strict=True)
    assert bundle.is_relative_to(SDK / "target")
    checked = seal(app, platform, bundle, product)
    assert before == inputs() and not run("after", "git", "status", "--porcelain", "-uall")
    record("receipt", dict(sdk=source, inputs=before, platform=platform, product=product, **checked))
    return product


def main():
    global OUT
    results = OUT
    platform, names = os.environ["PLATFORM"], os.environ["APPS"].split()
    assert platform in {"device", "simulator"} and names and all(s.isalpha() and s.isascii() for s in names)
    error = False
    OUT = results / "tools"
    OUT.mkdir()
    source, cli, apple = prepare()
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as table:
        print(f"### {platform.title()} bytes at `{source[0][:8]}`\n", file=table)
        print("| App | Executable bytes | Bundle bytes |\n| --- | ---: | ---: |", file=table)
        for name in names:
            print(f"Building {name}", flush=True)
            OUT = results / name
            OUT.mkdir()
            try:
                product = build(platform, sample(name), cli, apple, source)
                row = f"{product['executable_bytes']:,} | {product['bundle_bytes']:,}"
                print(f"{name} {row}", flush=True)
            except Exception:
                (OUT / "failure.txt").write_text(traceback.format_exc())
                row, error = "See failure.txt | —", True
                print(f"Could not qualify {name}", flush=True)
            print(f"| {name} | {row} |", file=table, flush=True)

    if error:
        raise SystemExit("Some apps failed. See each app’s build log.")


if __name__ == "__main__":
    main()
