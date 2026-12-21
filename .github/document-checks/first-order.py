"""Run each unmodified suite, then give both compilers the same regression."""
import hashlib
import json
import os
import subprocess as sp
import time
from pathlib import Path


def git(*args):
    return sp.check_output(["git", *args], text=True).strip()


def clean():
    assert git("show", "-s", "--format=%H %T").split() == [commit, tree]
    assert not git("status", "--porcelain", "-uall")


def run(name, args, expected=0, contains=""):
    start = time.monotonic_ns()
    file = receipts / (name + ".log")
    with file.open("xb") as output:
        rc = sp.run(args, stdout=output, stderr=sp.STDOUT, timeout=1200).returncode
    text = file.read_text()
    records[name] = dict(command=args, exit=rc, expected=expected, contains=contains,
                         passed=rc == expected and contains in text,
                         elapsed_ns=time.monotonic_ns()-start, log=hashlib.sha256(file.read_bytes()).hexdigest(),
                         tests=git("hash-object", regression))
    (receipts / "results.json").write_text(json.dumps(records, indent=2))


if __name__ == "__main__":
    root = Path(os.environ["RUNNER_TEMP"])
    commit, tree = os.environ["PRODUCT"], os.environ["PRODUCT_TREE"]
    fix = os.environ["FIRST_ORDER_FIX"]
    arm = {os.environ["FIRST_ORDER_MAIN"]: "main", fix: "change"}[commit]
    clean()
    receipts = root / "receipts/first-order"
    receipts.mkdir()
    records = {}
    regression = "contract/cli/tests/vnext/llp1223_001.rs"
    case = "llp1223_hygienic_outcome_and_exhaustive_match"
    test = "cargo test --locked --offline".split()
    contract = [*test, "-p", "contract", "--test", "all"]
    one = "test result: ok. 1 passed; 0 failed;"
    recovery = "preflight::regressions::interrupted_publication_recovers_before_retrying"
    run("recovery", [*contract, "--", "--exact", recovery], contains=one)
    run("contract", contract, contains="test result: ok.")
    run("type-and-lower", [*test, "-p", "contract-types", "-p", "contract-lower", "--no-fail-fast"],
        contains="test result: ok.")
    clean()
    blob = git("rev-parse", fix + ":" + regression)
    git("restore", "--source", fix, "--worktree", "--", regression)
    try:
        assert git("diff", "--name-only") == (regression if arm == "main" else "")
        assert git("hash-object", regression) == blob
        if arm == "main":
            run("initial-value", [*contract, case], 101, "[type-unknown-name] unknown name `name#view0`")
        else:
            run("initial-value", [*contract, case], contains=one)
    finally:
        git("restore", "--source", commit, "--worktree", "--", regression)
        clean()
    assert all(row["passed"] for row in records.values()), records
