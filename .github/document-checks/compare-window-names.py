import json
from pathlib import Path
import re
from runpy import run_path
import subprocess
import sys


def read_all_names(source, template, out):
    methods = re.findall(
        r"^  private func name\(of target:.*?^  }$", source, re.DOTALL | re.MULTILINE
    )
    if len(methods) != 1 or template.count("<LITERAL METHOD>") != 1:
        raise ValueError("expected the parser used by the app")
    swift = out / "read.swift"
    swift.write_text(template.replace("<LITERAL METHOD>", methods[0]))
    tool = out / "read"
    subprocess.run(["swiftc", "-Osize", swift, "-o", tool], check=True, timeout=120)
    answer = subprocess.check_output([tool], text=True, timeout=300)
    if answer.strip() != 'From the product 1115329 0 ""':
        raise RuntimeError(answer)
    return answer


def cost(arm):
    kit = run_path(str(Path(__file__).with_name("release.py")))
    here, pins, git = kit["HERE"], kit["PINS"], kit["git"]
    tree = json.loads((here / "try-that-name.json").read_bytes())[arm]
    parent, _ = pins["settings"]
    git("checkout", "-q", "--detach", parent)
    kit["check"]("settings")
    file = "host/macos/swift/Chrome.swift"
    git("apply", "--index", str(here / (arm + ".patch")))
    if git("write-tree") != tree or git("diff", "--cached", "--name-only") != file:
        raise RuntimeError("unexpected trial tree")
    git("-c", "user.name=App size test", "-c", "user.email=window-test@users.noreply.github.com",
        "commit", "-q", "-m", "Test the window name reader")
    if git("show", "-s", "--format=%P") != parent:
        raise RuntimeError("unexpected parent")
    pins[arm] = [git("rev-parse", "HEAD"), tree]
    kit["check"](arm)
    seen = read_all_names(
        (kit["ROOT"] / file).read_text(), (here / "window-names.swift.in").read_text(), kit["TEMP"]
    )
    kit["record"](kit["OUT"] / "reader.json", {
        "parent": pins["settings"], "trial": pins[arm], "allNames": seen,
        "source": kit["digest"](kit["ROOT"] / file), "test": kit["digest"](kit["TEMP"] / "read.swift"),
    })
    cases = [("Unchanged", "Shelf", "stock"), ("Shelf", "Shelf", "settings")]
    kit["main"](arm, cases)


if __name__ == "__main__":
    cost(sys.argv[1])
