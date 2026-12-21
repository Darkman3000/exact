"""Build both versions in the same directories. Keep each signed app before the next build."""
from pathlib import Path
from zipfile import ZipFile
import json, os, subprocess, sys, time, traceback
from capture import logged, read, sha, write
from seal import build, clean, pin, source, variants

here = Path(__file__).resolve().parent

def books(where):
    (where / "app.json").write_bytes((here / "app.json").read_bytes())
    yield "hello", source / "apps/hello"
    for case, _, _, text in variants((here / "app.contract").read_text()):
        (where / "app.contract").write_text(text)
        yield case, where
    (where / "app.contract").write_bytes((here / "delivery.contract").read_bytes())
    yield "delivery", where
    for name in ["alpha","bound","read-bound","just","checkbox","auto-checkbox","auto-switch","auto-select","auto-date"]:
        (where/"app.contract").write_bytes((here/(name+".contract")).read_bytes())
        yield name, where

def examine(app, result):
    build(app, result)
    product = json.loads((result / "product.json").read_bytes())["result"]
    binary = Path(product["executable"]).resolve(strict=True)
    bundle = binary.parent
    assert source in binary.parents
    links = bundle.parent / "Links.swift"
    terms = ("admittedButtons:", "ButtonEnvironment.install(",
             "calendarContext", "SceneDatePicker", "SelectFace", "witchMetric")
    chosen = [s for s in links.read_text().splitlines() if any(t in s for t in terms)] if links.exists() else []
    zip_path = result / (bundle.stem + ".zip")
    with ZipFile(zip_path) as z:
        assert z.read(bundle.name + "/" + binary.name) == binary.read_bytes()
    names = read("xcrun", "nm", "-j", binary)
    return dict(
        product=pin.split(), archive=sha(zip_path), contract=sha(app/"app.contract"),
        manifest=sha(app/"app.json"), links=sha(links) if links.exists() else None,
        selected=chosen, binary=sha(binary), bytes=binary.stat().st_size,
        bundleBytes=sum(p.stat().st_size for p in bundle.rglob("*") if p.is_file()),
        architecture=read("lipo", "-archs", binary),
        sdk=read("xcrun", "vtool", "-show-build", binary),
        sections=read("xcrun", "size", "-m", binary),
        symbolCounts={t:names.count(t) for t in ("CalendarFace", "Button", "Select", "Switch")},
    )

def visit(arm):
    assert arm in ("stock", "date")
    temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    out = temp/"book"/arm
    out.mkdir()
    app = temp/"library"
    app.mkdir(exist_ok=arm=="date")
    clean()
    logged(out/"bun.log", "bun", "install", "--frozen-lockfile", timeout=300)
    logged(out/"deps.log", "cargo", "fetch", "--locked", timeout=900)
    logged(out/"tool.log", "cargo", "build", "--locked", "--offline", "-p", "exact-apple-tool", timeout=2400)
    tool = source/"target/debug/exact-apple-tool"
    tool_hash = sha(tool)
    write(out/"product.json", dict(pin=pin.split(), tool=tool_hash,
          recipe=os.environ["GITHUB_SHA"], kit={
              p.relative_to(here).as_posix():sha(p) for p in here.rglob("*") if p.is_file()
          }))
    errors = {}
    for name, path in books(app):
        print(arm, name, time.strftime("%H:%M:%S"), flush=True)
        clean()
        question = name in ["checkbox","auto-checkbox","auto-switch","auto-select","auto-date"]
        result = out/"does-it-build"/name if question else out/name
        result.mkdir(parents=True)
        try:
            assert sha(tool)==tool_hash
            try:
                measured = examine(path,result)
            except subprocess.CalledProcessError as stopped:
                if not question: raise
                command = json.loads((result/"command.json").read_bytes())
                assert list(stopped.cmd)==command
                assert command[0:2]==["target/debug/exact-apple-tool","build"]
                write(result/"stopped.json",dict(exit=stopped.returncode,
                    stdout=sha(result/"product.json"),stderr=sha(result/"build.log")))
            else:
                write(result/"selected.json",measured)
        except Exception:
            errors[name] = traceback.format_exc()
            print(errors[name], flush=True)
    clean()
    write(out/"errors.json", errors)
    if errors: raise RuntimeError(list(errors))

if __name__ == "__main__":
    visit(*sys.argv[1:])
