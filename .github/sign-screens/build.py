"""Link and seal each test app with the same SDK."""
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from runpy import run_path
from traceback import format_exc

here = Path(__file__).resolve().parent
source = spec_from_file_location("signer", here.parent / "press-cost/sign.py")
signer = module_from_spec(source)
source.loader.exec_module(signer)

# Check the tools against the signer's own sample before building Rail.
results = signer.OUT
signer.OUT = results / "tools"
signer.OUT.mkdir()
facts, cli, apple = signer.prepare()
signer.record("prepared", facts)

errors = {}
cases = run_path(str(here / "cases.py"))["samples"]
for name, files in cases(here, here.parent / "press-cost"):
    signer.APP, signer.OUT = here.parent / "apps" / name, results / name
    signer.APP.mkdir(parents=True)
    signer.OUT.mkdir()
    for key, source in files.items():
        (signer.APP / key).write_text(source)
    hashes = {key: signer.sha(signer.APP / key) for key in files}
    try:
        signer.run("check", cli, "check", "ios", cwd=signer.APP)
        signer.run("test", cli, "test", cwd=signer.APP)
        signer.record("sealed", signer.build("core", facts["sdk"], hashes, cli, apple))
    except Exception as exc:
        errors[name] = str(exc)
        (signer.OUT / "stopped.txt").write_text(format_exc())
signer.OUT = results
signer.record("errors", errors)
if errors:
    raise SystemExit("See errors.json.")
