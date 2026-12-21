"""Run the release test and keep its geometry and screenshot together."""
import json
import re
import subprocess as sp
import sys
import tempfile
from pathlib import Path

from cover import OUT, closed_duo, read, sha, write


def receipt():
    paths = read("git", "diff", "--name-only", "HEAD").splitlines()
    return {p: read("git", "hash-object", p) for p in paths}


def results(log, work):
    folders = re.findall(r"(?m)^[ \t]*(/[^\n\r]+\.xcresult)\s*$", log)
    trace, shot = None, None
    for i, path in enumerate(dict.fromkeys(folders)):
        tool = ["xcrun", "xcresulttool"]
        for section in ("summary", "tests"):
            r = read(*tool, "get", "test-results", section, "--path", path)
            json.loads(r)
            (OUT / f"{i}-{section}.json").write_text(r)
        dest = work / str(i)
        read(*tool, "export", "attachments", "--path", path, "--output-path", dest)
        name = "Before touching Toggle"
        manifest = (dest / "manifest.json").read_bytes()
        (OUT / f"{i}-attachments.json").write_bytes(manifest)
        for test in json.loads(manifest):
            for item in test["attachments"]:
                if name not in item["suggestedHumanReadableName"]:
                    continue
                f = dest / item["exportedFileName"]
                assert f.resolve().parent == dest.resolve()
                data = f.read_bytes()
                if data.startswith(b"\x89PNG\r\n\x1a\n"):
                    assert shot is None
                    shot = OUT / "toggle.png"
                    shot.write_bytes(data)
                else:
                    assert trace is None
                    trace = json.loads(data)
                    assert trace["when"] == name
                    (OUT / "window.json").write_bytes(data)
    assert trace and shot, "No paired first-hit record. See the test results."
    return trace


def allocation(device):
    cmd = ["bun", "host/apple/build.mjs", "--test", "--ios", "--only",
           "RouteAllocationIOSTests", "--sim", device]
    before = receipt()
    expected = json.loads(Path(__file__).with_name("test-blobs.json").read_bytes())
    assert before == expected[read("git", "rev-parse", "HEAD")], before
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        log = work / "xcode.log"
        with log.open("wb") as f:
            test = sp.run(cmd, stdout=f, stderr=sp.STDOUT, timeout=6000)
        write("trial.json", command=cmd, exit=test.returncode, log_sha256=sha(log),
              before=before, after=receipt())
        text = log.read_text(errors="replace")
        if test.returncode:
            errors = re.findall(r"(?im)^.*(?:error:|failed).*$", text)
            (OUT / "failure.txt").write_text("\n".join(errors[-40:])[-32768:])
        trace = results(text, work)
        assert trace["portrait"] is True, trace
        if trace["device"]:
            assert trace["device"] == device, trace
        return test.returncode


if __name__ == "__main__":
    with closed_duo() as (phone, _):
        sys.exit(allocation(phone))
