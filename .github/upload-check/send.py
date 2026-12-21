"""Run the executor and Hermes tests at the two pinned upload revisions."""

import json
import os
import platform
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

REVISIONS = {
    "Release": ("83a3c4f89a4629112ce03d86db538dfdd53f6eab", "9df3d3fcbfe3fab3881e5d4fdfbcf4a8bbdc6d32"),
    "Parts": ("c6cce10d23557f2c74efc2382a224c5dc3fca762", "814f8fb1c5be2dc3773cafd195a689752072f69e"),
}
SYSTEMS = {
    "ubuntu-24.04": ("Linux", "x86_64-unknown-linux-gnu"),
    "windows-2025": ("Windows", "x86_64-pc-windows-msvc"),
    "macos-26": ("Darwin", "aarch64-apple-darwin"),
}


def check_tests(output, required):
    reason = []
    counts = re.findall(r"(?m)^test result: ok\. (\d+) passed; 0 failed;", output)
    if sum(map(int, counts)) == 0:
        reason.append("no passing suite")
    passed = re.findall(r"(?m)^test (\S+) \.\.\. ok\s*$", output)
    for test in required:
        if sum(name.split("::")[-1] == test for name in passed) != 1:
            reason.append(f"expected one pass for {test}")
    return reason


def trial(arm, os_name, receipts):
    commit, tree = REVISIONS[arm]
    system, target = SYSTEMS[os_name]
    if platform.system() != system:
        raise RuntimeError(f"{os_name} ran on {platform.system()}")
    report = {
        "commit": commit,
        "tree": tree,
        "recipe": os.environ["GITHUB_SHA"],
        "system": platform.platform(),
        "python": platform.python_version(),
        "steps": {},
    }

    def run(label, *args, tests=None):
        started = time.monotonic()
        log = receipts / (label + ".log")
        program = shutil.which(args[0])
        if not program:
            raise FileNotFoundError(args[0])
        with log.open("xb") as out:
            result = subprocess.run(
                [program, *args[1:]], stdout=out, stderr=subprocess.STDOUT
            )
        errors = [f"exit {result.returncode}"] if result.returncode else []
        if tests is not None:
            errors.extend(check_tests(log.read_text(encoding="utf8", errors="replace"), tests))
        report["steps"][label] = {
            "command": args,
            "required": tests,
            "seconds": round(time.monotonic() - started, 2),
            "errors": errors,
        }
        (receipts / "run.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
        print(f"{label} {'ok' if not errors else ', '.join(errors)}", flush=True)
        return not errors

    def git(*args):
        return subprocess.check_output(["git", *args]).decode("utf8").strip()

    if not run("fetch", "git", "fetch", "--no-tags", "origin", commit):
        return False
    if git("rev-parse", "FETCH_HEAD") != commit:
        raise RuntimeError("wrong fetch")
    if not run("checkout", "git", "checkout", "--detach", commit):
        return False

    def verify_revision(when):
        actual = git("log", "-1", "--format=%H %T")
        status = git("status", "--porcelain=v1", "--untracked-files=all")
        (receipts / (when + ".txt")).write_text(actual + "\n" + status, encoding="utf8")
        if actual != f"{commit} {tree}" or status:
            raise RuntimeError(f"unexpected source, see {when}.txt")

    verify_revision("before")
    if not run("install-rust", "rustup", "toolchain", "install"):
        return False
    run("rustc", "rustc", "-vV")
    version = (receipts / "rustc.log").read_text(encoding="utf8")
    if not {f"host: {target}", "release: 1.100.1"}.issubset(version.splitlines()):
        raise RuntimeError(f"expected Rust 1.100.1 for {target}")
    run("bun", "bun", "--version")
    run("bun-deps", "bun", "install", "--frozen-lockfile")
    run(
        "hermes", "cargo", "run", "--locked", "--manifest-path",
        "vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml", "--", "--target", target,
    )

    native = ["concurrent_uploads_of_one_file_each_send_the_named_part"] if arm == "Parts" else []
    file_tests = ["a_body_range_sends_that_part_of_the_file_and_only_its_path_and_range_cross",
                  "a_bad_file_part_is_refused_before_any_request"] if arm == "Parts" else []
    progress = ["an_upload_maps_its_bytes_sent_as_they_go_then_its_reply",
                "an_empty_upload_maps_no_progress_then_its_reply"]
    test = ["cargo", "test", "--locked", "-p"]
    hermes = [*test, "exact-js", "--test", "it"]
    run("executor", *test, "exact-executor", tests=native)
    run("hermes-files", *hermes, "body_from::", tests=file_tests)
    run("hermes-progress", *hermes, "upload::", tests=progress)

    verify_revision("after")
    return all(not step["errors"] for step in report["steps"].values())


if __name__ == "__main__":
    receipts = Path(os.environ["RUNNER_TEMP"]) / "receipts"
    sys.exit(0 if trial(*sys.argv[1:], receipts) else 1)
