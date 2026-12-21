"""Does a build-only window option stop a valid Mac update?"""
import json
import os
from pathlib import Path
import re
import subprocess as sp

pins = json.loads(Path(__file__).with_name("plain.json").read_bytes())
home = Path(os.environ["RUNNER_TEMP"]) / "results" / "fixtures" / "updates"
home.mkdir()
path = "host/macos/src/updates.rs"
unit = "delivery_records_the_host_features_a_plan_selects"
window_flags = {"dock": {"dock_when_open"}, "settings": {"named_sizes"}}
window_flags["both"] = set.union(*window_flags.values())

def git(*args):
    return sp.check_output(["git", *args], text=True).strip()

def verify(arm, donor=None):
    assert git("log", "-1", "--format=%H %T").split() == pins[arm]
    files = git("status", "--porcelain", "--untracked-files=all")
    assert files == ("M " + path if donor else ""), files
    assert git("write-tree") == pins[arm][1]
    blob = git("hash-object", path)
    assert blob == git("rev-parse", pins[donor or arm][0] + ":" + path)
    return {"commit": pins[arm][0], "tree": pins[arm][1], path: blob}

def test(arm, pkg, args, names, donor=None):
    before = verify(arm, donor)
    folder = home / "-".join([pkg, arm, donor or "release"])
    folder.mkdir()
    call = ["cargo", "test", "--locked", "-p", pkg, *args, "--", "--test-threads=1", "--color=never"]
    env = {**os.environ, "CARGO_TERM_COLOR": "never"}
    result = sp.run(call, env=env, capture_output=True, timeout=1800)
    (folder / "stdout").write_bytes(result.stdout)
    (folder / "stderr").write_bytes(result.stderr)
    after = verify(arm, donor)
    text = result.stdout.decode()
    observed = re.findall(r"^test (\S+) \.\.\. (.+)$", text, re.M)
    assert sorted(n.split("::")[-1] for n, _ in observed) == sorted(names), text
    assert before == after
    if donor:
        assert result.returncode == 101 and len(names) == 1 and observed[0][1] == "FAILED"
        values = dict(re.findall(r"^\s*(left|right): (\[.*\])$", text, re.M))
        selected, before_windows = (set(json.loads(values[k])) for k in ("left", "right"))
        assert before_windows <= selected and "store" in before_windows
        extra = selected - before_windows
        assert extra == window_flags[arm], extra
    else:
        assert result.returncode == 0 and all(v == "ok" for _, v in observed), text
        extra = set()
    report = dict(command=call, before=before, after=after, code=result.returncode,
                  observed=observed, extra=sorted(extra))
    (folder / "verdict.json").write_text(json.dumps(report, indent=2) + "\n")

def unit_test(arm, donor=None):
    test(arm, "exact-macos", ["--lib", unit], [unit], donor)

for arm in ["stock", "dock", "settings", "both"]:
    assert not git("status", "--porcelain", "--untracked-files=all")
    git("checkout", "-q", "--detach", pins[arm][0])
    unit_test(arm)
    if arm == "stock":
        continue
    git("restore", "--source=" + pins["stock"][0], "--worktree", "--", path)
    try:
        unit_test(arm, "stock")
    finally:
        git("restore", "--worktree", "--", path)
        verify(arm)

test("both", "exact-delivery", ["--test", "mac_host"], [
    "an_update_needing_an_unlinked_host_feature_is_refused_before_staging",
    "a_binary_without_host_requirements_keeps_its_rules",
])
