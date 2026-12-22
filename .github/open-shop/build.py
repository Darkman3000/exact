"""Build separate signed apps so a failed swipe doesn’t cost another prebuild."""
from pathlib import Path
from importlib.util import module_from_spec, spec_from_file_location
from textwrap import indent
from traceback import format_exc

def windowed(app):
    files = {p.name: p.read_bytes() for p in app.glob("app.*")}
    s = files["app.contract"].decode()
    start = s.index("\ncomponent Rows:\n")
    outer = s[:start]
    rows = s[s.index("      for i ", start):].strip("\n")
    rows = rows.replace("range(count)", "range(rowsOf(e.params.rows))")
    before = 'scroll id=`rows-${e.id}` flex=1 min-height=0:\n              Rows(count=rowsOf(e.params.rows))'
    assert outer.count(before) == 2
    after = ('list id=`rows-${e.id}` virtualized=true listStyle="none" '
             'estimated-item-height=32 flex=1 min-height=0:\n' + indent(rows, " " * 8))
    files["app.contract"] = outer.replace(before, after).encode()
    return files


def screens(sdk, temp, first):
    window = temp / "window"
    window.mkdir()
    for key, source in windowed(first).items():
        (window / key).write_bytes(source)
    return {
        "plain": first,
        "windowed": window,
        "shop": sdk / "apps/shop",
        "notes": sdk / "apps/notes",
        "signed-in": sdk / "apps/notes/release",
    }


def main(signer):
    results = signer.OUT
    signer.OUT = results / "tools"
    signer.OUT.mkdir()
    facts, cli, apple = signer.prepare()
    signer.record("prepared", facts)

    errors = {}
    for name, app in screens(signer.SDK, signer.TEMP, signer.APP).items():
        signer.APP, signer.OUT = app, results / name
        signer.OUT.mkdir()
        try:
            files = {p.name: signer.sha(p) for p in app.glob("app.*")}
            signer.record("inputs", dict(directory=str(app), files=files))
            signer.run("check", cli, "check", "ios", cwd=app)
            if "app.test.contract" in files:
                signer.run("test", cli, "test", cwd=app)
            if app.is_relative_to(signer.SDK):
                signer.run("source", "git", "ls-tree", "-r", "HEAD", "--", app.relative_to(signer.SDK))
            signer.record("sealed", signer.build("core", facts["sdk"], files, cli, apple))
            print(f"Built {name}", flush=True)
        except Exception as exc:
            errors[name] = str(exc)
            (signer.OUT / "stopped.txt").write_text(format_exc())
    signer.OUT = results
    signer.record("errors", errors)
    if errors:
        raise SystemExit(f"Could not build {', '.join(errors)}.")


if __name__ == "__main__":
    path = Path(__file__).resolve().parent.parent / "press-cost/sign.py"
    spec = spec_from_file_location("builder", path)
    builder = module_from_spec(spec)
    spec.loader.exec_module(builder)
    main(builder)
