"""Give main and a window change the same cold tests on the same runner."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time


def select(env, arm):
    pins = {key: env[key] for key in ("BASE", "PRODUCT", "BASE_TREE", "PRODUCT_TREE")}
    if arm == "main":
        for a, b in (("BASE", "PRODUCT"), ("BASE_TREE", "PRODUCT_TREE")):
            pins[a], pins[b] = pins[b], pins[a]
    elif arm != "change":
        raise ValueError(arm)
    assert all(re.fullmatch("[a-f0-9]{40}", p) for p in pins.values())
    assert pins["BASE_TREE"] != pins["PRODUCT_TREE"]
    return pins


def both_revisions(script):
    assert hashlib.sha256(script).hexdigest() == "053dbf1b2b851ef9a60e68278caed58742bb58ad0e2379114e21555a498b94cb"
    # In the reverse diff, the base contains the proposed change.
    fetch = b'git fetch -q origin "$PRODUCT"'
    assert script.count(fetch) == 1
    return script.replace(fetch, b'git fetch -q origin "$BASE"\n' + fetch)


def examined(folder, pins):
    def verdict(phase):
        r = json.loads((folder / (phase + ".json")).read_bytes())
        code = int((folder / (phase + ".exit")).read_text())
        budget = 3600000 if phase == "longer" else 30000
        assert r["budget_ms"] == budget and r["passed"] == (code == 0)
        assert r["base"] == pins["BASE"] and r["tree"] == pins["PRODUCT_TREE"]
        assert not r["build_budget_exceeded"] and not r["widened"]
        return r

    revision = (folder / "product.txt").read_text().split()[:2]
    assert revision == [pins["PRODUCT"], pins["PRODUCT_TREE"]]
    cold = verdict("cold")
    assert not any(v["reused"] for v in cold["passed_units"])
    if not cold["passed"]:
        assert verdict("longer")["passed"]
    warm = verdict("warm")
    assert warm["passed"] and warm["changed"] == cold["changed"]
    commands = {}
    for run in warm["passed_units"]:
        key = run["key"]
        commands[run["unit"]] = {k: key[k] for k in ("command", "tools", "budget")}
    assert len(commands) == len(warm["passed_units"]) > 0
    return dict(paths=sorted(warm["changed"]), commands=commands, coldPass=cold["passed"])


def compare(env):
    assert (env["GITHUB_ACTIONS"], env["GITHUB_REPOSITORY"]) == ("true", "expo/exact")
    runner = Path(env["RUNNER_TEMP"]).resolve(strict=True)
    measurements = {}
    order = env["ORDER"].split()
    assert sorted(order) == ["change", "main"]
    script = runner / "two-pins.sh"
    script.write_bytes(both_revisions((runner / "check.sh").read_bytes()))
    cpu = next(x.split(":", 1)[1].strip() for x in Path("/proc/cpuinfo").read_text().splitlines()
               if x.startswith("model name"))
    receipts = runner / "receipts"
    for arm in order:
        pins = select(env, arm)
        folder = receipts / arm
        record = dict(start=time.time(), pins=pins, load=os.getloadavg(),
                      lab=env["GITHUB_SHA"], cpu=cpu, processors=len(os.sched_getaffinity(0)),
                      image=env.get("ImageVersion"), script=hashlib.sha256(script.read_bytes()).hexdigest())
        with tempfile.TemporaryDirectory(dir=runner) as path:
            result = subprocess.run(["bash", script], cwd=path, env=dict(env, **pins, RUNNER_TEMP=path))
            record.update(exit_code=result.returncode, end=time.time())
            shutil.copytree(Path(path) / "receipts", folder)
            (folder / "visit.json").write_text(json.dumps(record))
    for arm in order:
        assert json.loads((receipts / arm / "visit.json").read_bytes())["exit_code"] == 0
        measurements[arm] = examined(receipts / arm, select(env, arm))
    base, patch = measurements["main"], measurements["change"]
    measurements.update(samePaths=base["paths"] == patch["paths"],
                        sameTests=base["commands"] == patch["commands"])
    (receipts / "comparison.json").write_text(json.dumps(measurements, indent=2))


if __name__ == "__main__":
    compare(os.environ)
