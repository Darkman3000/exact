"""Assemble this visit from public Git objects and two GitHub build artifacts."""
import json
import os
import re
import subprocess as sp
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SEALED = Path(os.environ["RUNNER_TEMP"]) / "sealed"


def git(*args):
    return sp.check_output(["git", *args])


def assemble():
    kit = SEALED / "kit"
    kit.mkdir(parents=True)
    other = json.loads((HERE/"reuse.json").read_bytes())
    ours = ["Read.m", "audit.py", "builds.json", "visit.py", "kit.sha256"]
    assert not set(ours).intersection(other)
    for name in ours:
        (kit/name).write_bytes((HERE/name).read_bytes())
    for name, source in other.items():
        assert re.fullmatch("[A-Za-z][A-Za-z._-]*", name)
        assert re.fullmatch("[a-f0-9]{40}", source["pin"])
        obj = f'{source["pin"]}:{source["path"]}'
        assert git("rev-parse", obj).decode().strip() == source["blob"]
        with (kit/name).open("xb") as f:
            f.write(git("cat-file", "blob", obj))
    sp.run(["git", "apply", HERE/"phone-name.patch"], check=True, cwd=kit)
    sp.run(["shasum", "-a", "256", "-c", "kit.sha256"], check=True, cwd=kit)


def download():
    dest = SEALED/"archives"
    dest.mkdir()
    pins = json.loads((HERE/"builds.json").read_bytes())
    project = "repos/expo/exact/actions"
    run_id = pins["run"]
    commit, _ = pins["revision"].split()
    run = json.loads(sp.check_output(["gh", "api", f"{project}/runs/{run_id}"]))
    want = dict(id=run_id, run_attempt=pins["attempt"], head_sha=commit, status="completed",
                conclusion="success", event="push", head_branch=pins["branch"], path=pins["workflow"])
    assert {k: run[k] for k in want} == want
    assert run["repository"]["full_name"] == run["head_repository"]["full_name"] == "expo/exact"
    for arm, expected in pins["arms"].items():
        assert arm in ("release", "review") and isinstance(expected["id"], int)
        route = f"{project}/artifacts/{expected['id']}"
        cmd = ["gh", "api", route]
        a = json.loads(sp.check_output(cmd))
        assert (a["workflow_run"]["head_sha"], a["workflow_run"]["id"]) == (commit, run_id)
        assert a["id"] == expected["id"] and a["name"] == arm and not a["expired"]
        assert a["digest"] == "sha256:" + expected["sha256"] and a["size_in_bytes"] == expected["bytes"]
        with (dest/(arm + ".zip")).open("xb") as f:
            sp.run(["gh", "api", route+"/zip"], check=True, stdout=f, stderr=sp.DEVNULL, timeout=900)


if __name__ == "__main__":
    dict(assemble=assemble, download=download)[sys.argv[1]]()
