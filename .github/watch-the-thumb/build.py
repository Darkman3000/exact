"""Build the reporter's two files and five ways to move the indicator."""
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from shutil import copyfile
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
for name in ("reported", "cover", "edge", "inset", "clipped", "rows"):
    signer.APP, signer.OUT = here.parent / name / "rail", results / name
    signer.APP.mkdir(parents=True)
    signer.OUT.mkdir()
    inputs = {"app.contract": here / f"{name}.contract", "app.json": here / "app.json"}
    hashes = {key: signer.sha(path) for key, path in inputs.items()}
    for key, path in inputs.items():
        copyfile(path, signer.APP / key)
    try:
        signer.run("check", cli, "check", "ios", cwd=signer.APP)
        signer.record("sealed", signer.build("core", facts["sdk"], hashes, cli, apple))
    except Exception as exc:
        errors[name] = str(exc)
        (signer.OUT / "stopped.txt").write_text(format_exc())
signer.OUT = results
signer.record("errors", errors)
if errors:
    raise SystemExit("See errors.json.")
