"""Build the Loans example with the day picker from the pinned release tree."""
import json
import os
import traceback
from hashlib import sha256
from zipfile import ZipFile
from pathlib import Path
from build import build
from capture import logged, read, sha, write

pin = os.environ["PRODUCT"] + " " + os.environ["PRODUCT_TREE"]
out = Path(os.environ["RUNNER_TEMP"]).resolve() / "book"
source = Path(os.environ["GITHUB_WORKSPACE"]).resolve(strict=True)


def clean():
    assert Path.cwd() == source
    assert pin == read("git", "show", "-s", "--format=%H %T")
    assert not read("git", "status", "--porcelain")


def variants(source):
    sized = 'button press=resize testId="resize"'
    assert source.count(sized) == 1
    field, = (line.strip() for line in source.splitlines() if 'input type="date"' in line)
    assert source.count(field) == 1
    for name, buttons, dates in [
        ("loans", False, True),
        ("both", True, True),
        ("button", True, False),
        ("plain", False, False),
    ]:
        body = source if dates else source.replace(field, 'text day testId="return-date"')
        if buttons:
            body = body.replace(sized, sized + ' appearance="auto" -exact-control-size="small"')
        yield name, buttons, dates, body


def selections(links, buttons, dates):
    lines = links.read_text().splitlines()
    def matches(term): return [line for line in lines if term in line]
    admitted = matches("let admittedButtons:")
    install = matches("ButtonEnvironment.install(")
    day, calendar = matches("SceneDatePicker"), matches("calendarContext")
    assert len(admitted) == int(buttons or dates)
    assert any("ButtonFace(style:" in s for s in admitted) == buttons
    assert bool(install) == (buttons or dates)
    assert bool(day) == bool(calendar) == dates
    return admitted + install + day + calendar


def seal(app, result, buttons, dates):
    result.mkdir()
    build(app, result)
    paths = json.loads((result / "product.json").read_bytes())["result"]
    binary = Path(paths["executable"]).resolve(strict=True)
    assert source in binary.parents and binary.name == "Loans"
    links = binary.parent.parent / "Links.swift"
    receipt = dict(buttons=buttons, dates=dates, lines=selections(links, buttons, dates),
        links=sha(links), contract=sha(app / "app.contract"),
        plan=sha(binary.parent / "hello.plan"), binary=sha(binary),
        picker=sha(Path("apple/swift/DatePicker.swift")),
        architecture=read("lipo", "-archs", binary),
        build=read("xcrun", "vtool", "-show-build", binary))
    write(result / "selected.json", receipt)
    clean()
    return receipt


def main():
    clean()
    assert Path(os.environ["CARGO_TARGET_DIR"]) == source / "target"
    assert not Path("target").exists()
    logged(out / "bun.log", "bun", "install", "--frozen-lockfile", timeout=300)
    logged(out / "fetch.log", "cargo", "fetch", "--locked", timeout=900)
    log = out / "tools.log"
    logged(log, "cargo", "build", "--locked", "--offline", "-p", "exact-apple-tool",
           "--message-format=json", timeout=2400)
    units = [json.loads(s) for s in log.read_text().splitlines() if s.startswith("{")]
    units = [u for u in units if u.get("reason") == "compiler-artifact"]
    assert units and all(u["fresh"] is False for u in units)
    tool, = [Path(u["executable"]) for u in units
             if u["target"]["name"] == "exact-apple-tool" and u["executable"]]
    assert tool.samefile("target/debug/exact-apple-tool")
    write(out / "source.json", dict(pin=pin, units=len(units), tool=sha(tool)))
    clean()
    here = Path(__file__).resolve().parent
    app = out.parent / "loan-terms"
    app.mkdir()
    (app / "app.json").write_bytes((here / "app.json").read_bytes())
    releases, errors = {}, {}
    for name, buttons, dates, body in variants((here / "app.contract").read_text()):
        print("Building", name, "at", pin, flush=True)
        clean()
        (app / "app.contract").write_text(body)
        try:
            releases[name] = seal(app, out / name, buttons, dates)
        except Exception:
            errors[name] = traceback.format_exc()
            print(errors[name], flush=True)
    write(out / "missing.json", errors)
    assert not errors
    assert releases["loans"]["contract"] == sha(here / "app.contract")
    assert len({v["plan"] for v in releases.values()}) == 4
    write(out / "selected.json", releases["loans"])
    for name, product in releases.items():
        with ZipFile(out / name / "Loans.zip") as z:
            for key, path in (("binary", "Loans"), ("plan", "hello.plan")):
                assert sha256(z.read("Loans.app/" + path)).hexdigest() == product[key]
    clean()


if __name__ == "__main__":
    main()
