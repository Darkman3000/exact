"""Compare two releases at the same paths with the same compiler."""
import json, os, shutil, gzip, sys, traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import build
from build import SDK, TEMP, run, record, sha

results = TEMP / "results"
spec = json.loads(Path(__file__).with_name("pair.json").read_bytes())

def select(which, first):
    target = SDK / "target"
    dirs = dict(target=str(target), checkout=str(SDK), tree=spec["before"]["tree"])
    if os.environ["RUNNER_ENVIRONMENT"] != "github-hosted" or "CARGO_TARGET_DIR" in os.environ:
        raise SystemExit("Use a fresh GitHub-hosted Mac with a local target.")
    assert Path.cwd() == SDK and target.resolve() == target and not target.is_symlink()
    head = run("initial", "git", "show", "-s", "--format=%H %T").decode().split()
    assert head == [spec["before"][k] for k in ("pin","tree")]
    assert not run("clean", "git", "status", "--porcelain", "-uall")
    if not first:
        # The prior step has saved the first build’s maps, apps and receipts.
        assert json.loads((results/"before/fresh.json").read_bytes()) == dirs
        run("clean-target", "cargo", "clean", "--target-dir", target)
    assert not target.exists()
    record("fresh", dirs)
    source = spec[which]
    if which == "after":
        run("select", "git", "checkout", "--quiet", "--detach", source["pin"])
    os.environ.update(PRODUCT=source["pin"], TREE=source["tree"])

def same_compiler(first, logs):
    tools = {}
    for tool in ("swiftc", "clang", "ld"):
        path = Path(run("find-"+tool, "xcrun", "--find", tool).decode().strip()).resolve(strict=True)
        tools[str(path)] = sha(path)
    rust = Path(run("sysroot", "rustc", "--print", "sysroot").decode().strip()) / "bin/rustc"
    tools[str(rust)] = sha(rust)
    files = ("host", "architecture", "rustc", "xcode")
    versions = {k:gzip.decompress((build.OUT/(k+".stdout.gz")).read_bytes()).decode() for k in files}
    versions["iphoneos"] = run("device-sdk", "xcrun", "--sdk", "iphoneos", "--show-sdk-build-version").decode().strip()
    compiler = dict(versions=versions, tools=tools)
    record("compiler", compiler)
    if not first:
        assert json.loads((logs/"before/tools/compiler.json").read_bytes()) == compiler

def cargo(test):
    return ["cargo", "test", "--offline", "--locked", "-p", "exact-apple-tool",
            "--test", "ratchets", "--", "--ignored", "--exact", test, "--test-threads=1"]

def budget(test):
    evidence = SDK / "target/lane/device-ratchets.json"
    if test == spec["judges"][0]:
        assert not evidence.exists()
    try:
        output = run("judge", *cargo(test), "--nocapture").decode()
        assert f"test {test} ... " in output and "test result: ok. 1 passed; 0 failed; 0 ignored" in output
        if test == spec["judges"][0]:
            sizes = json.loads(evidence.read_bytes())
            for app in ("hello", "reference", "notes", "images", "list", "navigation"):
                assert sizes[app]["executable_bytes"] > 0
    finally:
        if test == spec["judges"][0] and evidence.exists():
            shutil.copyfile(evidence, build.OUT / evidence.name)

def size(name, first, source, cli, apple):
    app = SDK/"apps"/name if name in {"hello", "shop", "notes"} else TEMP/name
    old = results/"before"/name/"receipt.json"
    if first:
        assert build.sample(name) == app
    new = build.build(os.environ["PLATFORM"], app, cli, apple, source)
    text = f"{new['executable_bytes']:,} executable bytes"
    if first:
        return text
    baseline = json.loads(old.read_bytes())
    current = json.loads((build.OUT/"receipt.json").read_bytes())
    for key in ("inputs", "platform", "bundle", "executable", "identifier"):
        assert baseline[key] == current[key]
    before = json.loads(old.with_name("link.json").read_bytes())
    after = json.loads((build.OUT/"link.json").read_bytes())
    assert before["argv"] == after["argv"] and before["cwd"] == after["cwd"]
    prev = baseline["product"]
    changes = {k:new[k] - prev[k] for k in ("executable_bytes", "bundle_bytes")}
    keys = prev["ledger"].keys() | new["ledger"].keys()
    components = {k:new["ledger"].get(k,0) - prev["ledger"].get(k,0) for k in sorted(keys)
                  if new["ledger"].get(k,0) != prev["ledger"].get(k,0)}
    assert sum(components.values()) == changes["bundle_bytes"]
    record("change", dict(**changes, components=components))
    return text + f" ({changes['executable_bytes']:+,})"

def main(which):
    group = os.environ["GROUP"]
    ceilings = group == "budgets"
    first = which == "before" or ceilings
    logs = build.OUT = results / which
    logs.mkdir()
    select(which, first)
    build.OUT = logs / "tools"
    build.OUT.mkdir()
    source, cli, apple = build.prepare()
    same_compiler(first, results)
    if ceilings:
        run("host-catalogue", apple, "prebuild", "host")
        run("device-catalogue", apple, "prebuild", "device")

    errors = []
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as table:
        print(f"\n### {group.title()} at {source[0][:8]}\n\n| Check | Result |\n| --- | --- |", file=table)
        for name in spec["judges"] if ceilings else spec["groups"][group]:
            build.OUT = logs / name
            build.OUT.mkdir()
            print(f"Checking {name}", flush=True)
            try:
                if ceilings:
                    budget(name)
                    result = "Within limits"
                else:
                    result = size(name, first, source, cli, apple)
            except Exception:
                (build.OUT/"error.txt").write_text(traceback.format_exc())
                errors.append(name)
                result = "Could not verify"
            print(f"{name} • {result}", flush=True)
            print(f"| {name} | {result} |", file=table, flush=True)
            assert not run("unchanged", "git", "status", "--porcelain", "-uall")
    build.OUT = logs
    record("unverified", errors)
    if errors:
        raise SystemExit(f"See error.txt for {', '.join(errors)}.")

if __name__ == "__main__":
    main(sys.argv[1])
