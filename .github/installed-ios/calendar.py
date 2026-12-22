"""Run the signed simulator test with Exact's own feed, launcher and signer."""
import gzip
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

mode, inputs, results = sys.argv[1:]
inputs = Path(inputs).resolve(strict=True)
results = Path(results).resolve(strict=True)
sdk = Path.cwd()
native = {"prepare": False, "style": True, "calendar": True}[mode]
assert sys.platform == ("darwin" if native else "linux"), "Run signed simulator tests on a Mac. The Linux check uses prepare."


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def save(name, content):
    with (results / name).open("x") as f:
        json.dump(content, f, indent=2)


def run(name, *args, cwd=sdk):
    start = time.monotonic()
    args = list(map(str, args))
    p = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True)
    end = time.monotonic()
    save(name + ".json", dict(argv=args, cwd=str(cwd), code=p.returncode, start=start, end=end))
    for key in ("stdout", "stderr"):
        with gzip.open(results / f"{name}.{key}.gz", "xb") as f:
            f.write(getattr(p, key))
    if p.returncode:
        print(p.stderr[-1400:].decode(errors="replace"), file=sys.stderr)
        if native and shutil.which("santactl") and p.returncode in (-9, 137):
            tool = shutil.which(args[0]) or args[0]
            with (results / (name + ".santa")).open("xb") as f:
                subprocess.run(["santactl", "fileinfo", "--key", "Rule", tool], stdout=f, stderr=f)
    state = "failed" if p.returncode else "finished"
    print(f"{name} {state} in {end-start:.1f}s", flush=True)
    p.check_returncode()
    return p.stdout


def lock(root):
    entries = tomllib.loads((root / "Cargo.lock").read_text())["package"]
    return {tuple(p.get(k) for k in ("name", "version", "source", "checksum")) for p in entries}


def build_tools(temp):
    args = [] if native else ["--offline"]
    dest = sdk / "target"
    os.environ.setdefault("CARGO_TARGET_DIR", str(dest))
    stream = run("tools", "cargo", "build", *args, "--locked", "-p", "exact-cli", "-p", "exact-apple-tool",
                 "-p", "contract", "-p", "exact-js-ts-build", "--bin", "contract", "--bin", "exact",
                 "--bin", "exact-apple-tool", "--bin", "exact-ts-build", "--message-format=json")
    bins = {r["target"]["name"]: Path(r["executable"]).resolve(strict=True)
            for r in map(json.loads, stream.splitlines()) if r.get("executable") and r["target"]["kind"] == ["bin"]}
    assert bins.keys() >= {"exact", "contract", "exact-apple-tool", "exact-ts-build"}

    bins_for_check = bins.copy()
    if mode != "style":
        cache = Path(os.environ.get("XDG_CACHE_HOME", Path.home()/".cache"))
        default = cache / "exact/ts-tools/esbuild-0.28.2-tsc-7.0.2"
        ts = Path(os.environ.get("EXACT_TS_TOOLS_DIR", default)).resolve(strict=True)
        private = temp / "ts-tools"
        (private/"bin").mkdir(parents=True)
        (private/"bin/esbuild").symlink_to(ts/"bin/esbuild")
        (private/"lib").symlink_to(ts/"lib")
        (private/"bin/exact-ts-build").symlink_to(bins["exact-ts-build"])
        os.environ["EXACT_TS_TOOLS_DIR"] = str(private)
        bins_for_check.update(bundler=ts/"bin/esbuild", typescript=ts/"lib/tsc")
        assert run("esbuild", bins_for_check["bundler"], "--version").strip() == b"0.28.2"
        assert run("tsc", bins_for_check["typescript"], "--version").strip() == b"Version 7.0.2"
    save("tool-pins.json", {k: digest(v) for k, v in bins_for_check.items()})
    for p in bins.values():
        os.environ["PATH"] = f"{p.parent}:{os.environ['PATH']}"
    os.environ["PUSHER"] = str(bins["exact"])
    return bins["contract"]


def versions():
    def app(name):
        return {f.name: f.read_text() for f in (inputs / name).glob("app.*")}

    red = app("red")
    def edit(label="Today", color="red", padding="24", condition="count == 1"):
        source = (red["app.contract"]
                  .replace("Today", label)
                  .replace('color="red"', f'color="{color}"')
                  .replace("padding-top=24", f"padding-top={padding}")
                  .replace("count == 1", condition))
        return {**red, "app.contract": source}

    return dict(red=red, label=edit(label="Home"), room=edit(label="Home", padding="32"),
                blue=edit(label="Later", color="blue", padding="32"),
                condition=edit(condition="count > 0 && count < 3"),
                padding=edit(padding="40"), safe=edit(padding='"env(safe-area-inset-top)"'),
                today=app("today"), tomorrow=app("tomorrow"))


def compile_days(contract):
    base = results / "cards"
    base.mkdir()
    os.environ["CARDS"] = str(base)
    for card, files in versions().items():
        assert card.isascii() and card.islower() and card.isalpha()
        if native and ("app.ts" in files) != (mode == "calendar"):
            continue
        src = base / card / "source"
        dest = base / card / "compiled"
        src.mkdir(parents=True)
        dest.mkdir()
        assert {"app.json", "app.contract"} <= files.keys() <= {"app.json", "app.contract", "app.ts"}
        for name, contents in files.items():
            (src / name).write_text(contents)
        plan = dest / "hello.plan"
        run("check-" + card, os.environ["PUSHER"], "check", "ios", cwd=src)
        run("compile-" + card, contract, "build", "app.contract", "--target", "ios", "-o", plan, cwd=src)
        assert plan.stat().st_size > 0
        assert (dest / "app.ibc").is_file() == ("app.ts" in files)
        assert all((src / name).read_text() == value for name, value in files.items())


def prepare_crate(project):
    # Compile the repo's existing journey as a test of a separate crate.
    # Its new child module can call the launch, store and origin helpers.
    src = project / "src"
    copies = {src/"journey.rs": sdk/"apple/tool/tests/delivery_simulator.rs",
              src/"account_origin/link.rs": sdk/"apple/tool/tests/account_origin/link.rs",
              src/"journey/cards.rs": inputs/"cards.rs",
              src/"journey/signer.rs": sdk/"delivery/tests/common/mod.rs"}
    for here, original in copies.items():
        here.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(original, here)
    run("format", "rustfmt", "--edition", "2021", src/"journey/cards.rs")
    if native:
        assert (src/"journey/cards.rs").read_bytes() == (inputs/"cards.rs").read_bytes()
    else:
        shutil.copyfile(src/"journey/cards.rs", results/"formatted.rs")
    for here, original in copies.items():
        if original != inputs/"cards.rs":
            assert here.read_bytes() == original.read_bytes()
    with (src/"journey.rs").open("a") as f:
        f.write("\nmod cards;\n")
    (src/"lib.rs").write_text("#[cfg(test)]\nmod journey;\n")
    save("test-pins.json", {str(p.relative_to(project)): digest(p) for p in sorted(src.rglob("*.rs"))})

    name = "when-an-update-opens"
    apple = sdk / "apple/tool"
    package = tomllib.loads((apple / "Cargo.toml").read_text())
    deps = {**package["dependencies"], **package["dev-dependencies"], **package["target"]["cfg(unix)"]["dev-dependencies"],
            "exact-apple-tool": dict(path=".")}
    def dependency(key):
        spec = deps[key]
        if isinstance(spec, str):
            value = json.dumps(spec)
        else:
            if "path" in spec:
                location = (apple / spec["path"]).resolve(strict=True)
                assert location.is_relative_to(sdk)
                spec["path"] = str(location)
            value = "{" + ", ".join(f"{k}={json.dumps(v)}" for k, v in spec.items()) + "}"
        return f"{key} = {value}"
    needed = "contract exact-apple-tool exact-plan exact-delivery exact-trust ring rustix serde_json sha2 tempfile".split()
    manifest = "\n".join(["[package]", f'name="{name}"', 'version="0.0.0"', 'edition="2021"', "[dev-dependencies]",
                          *map(dependency, needed)])
    path = project / "Cargo.toml"
    path.write_text(manifest)
    shutil.copyfile(sdk / "Cargo.lock", project / "Cargo.lock")
    run("resolve", "cargo", "metadata", "--offline", "--format-version", "1", "--manifest-path", path)
    assert lock(project) - lock(sdk) == {(name, "0.0.0", None, None)}
    for part in ("Cargo.toml", "Cargo.lock"):
        shutil.copyfile(project / part, results / part)
    return path


def main():
    assert not run("clean", "git", "status", "--porcelain", "-uall")
    source = run("source", "git", "show", "-s", "--format=%H %T")
    pin = json.loads((inputs / "release.json").read_bytes())
    assert source.decode().split() == [pin["commit"], pin["tree"]], f'Use the SDK at {pin["commit"]}.'
    run("rustc", "rustc", "-Vv")
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        contract = build_tools(root)
        compile_days(contract)
        path = prepare_crate(root)
        selector = {"style":"open_the_staged_style", "calendar":"open_the_staged_calendar",
                    "prepare":"preflight_with_fixture_bytes"}[mode]
        case = "journey::cards::" + selector
        test = run("test", "cargo", "test", "--offline", "--locked", "--lib", "--manifest-path", path,
                   "--", case, "--exact", "--ignored", "--nocapture").decode()
        assert f"test {case} ... " in test
        assert "test result: ok. 1 passed; 0 failed; 0 ignored" in test
    assert not run("unchanged", "git", "status", "--porcelain", "-uall")


if __name__ == "__main__":
    main()
