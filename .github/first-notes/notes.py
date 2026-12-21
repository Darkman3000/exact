"""Use a standalone Notes app linked to the checked-out Exact 2 build."""
import hashlib
import itertools
import json
import os
import subprocess as sp
import time
from pathlib import Path

TEMP = Path(os.environ["RUNNER_TEMP"])
OUT = TEMP / "results"
HERE = Path(__file__).resolve().parent
APP = TEMP / "first-notes"
CASES = tuple(itertools.product(["plain", "tabs"], ["disabled", "automatic", "default"]))


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def record(p, obj):
    with p.open("x") as f:
        json.dump(obj, f, indent=2)


def run(folder, cmd, cwd=APP):
    folder.mkdir()
    result, error = folder / "stdout", folder / "stderr"
    start = time.monotonic_ns()
    with result.open("xb") as out, error.open("xb") as err:
        rc = sp.run(cmd, cwd=cwd, stdout=out, stderr=err, timeout=3900).returncode
    record(folder / "command.json", dict(command=list(map(str, cmd)), cwd=str(cwd), exit=rc,
           start=start, end=time.monotonic_ns(), stdout=sha(result), stderr=sha(error)))
    assert rc == 0, f"{folder.name} exited {rc}"
    return result.read_bytes()


def create():
    assert not APP.exists(), APP
    run(OUT / "scaffold", ["bun", "scripts/exact.mjs", "new", APP], Path.cwd())
    declare = "import { namePlatform } from './scripts/app-shells.mjs'; console.log(namePlatform(process.argv[1], 'ios'));"
    run(OUT / "name-ios", ["bun", "-e", declare, str(APP)], Path.cwd())
    (OUT / "name-ios/app.json").write_bytes((APP / "app.json").read_bytes())
    for name in ["app.ts", "app.test.contract"]:
        dest = APP / name
        assert dest.is_file()
        dest.write_bytes((HERE / name).read_bytes())


def inputs():
    return {name: sha(APP / name) for name in
            ("app.ts", "app.contract", "app.test.contract", "app.json", "exact.mjs")}


def contract(kind, placement):
    assert (kind, placement) in CASES
    text = (HERE / (kind + ".contract")).read_text()
    attr = ' navigationVerticalBar="disabled"'
    assert text.count(attr) == 1
    return text.replace(attr, "" if placement == "default" else f' navigationVerticalBar="{placement}"')


def prepare(kind, placement):
    folder = OUT / f"{kind}-{placement}"
    folder.mkdir()
    (APP / "app.contract").write_text(contract(kind, placement))
    files = inputs()
    record(folder / "inputs.json", files)
    cli = ["bun", "exact.mjs", "contract"]
    run(folder / "types", [*cli, "types", "app.contract", "-o", "app.contract.d.ts"])
    diagnostics = json.loads(run(folder / "compile", [*cli, "build", "app.contract", "--json"]))
    assert diagnostics == [], diagnostics
    assert inputs() == files
    return folder


if __name__ == "__main__":
    create()
    for case in CASES:
        print(*case, flush=True)
        prepare(*case)
