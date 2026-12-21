"""Keep the app we drove so another desktop can open the same signed bits."""
import json
import os
import stat
import subprocess
from hashlib import file_digest, sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

temp = Path(os.environ["RUNNER_TEMP"])
receipts = temp / "receipts"
recipe = json.loads((receipts/"pins.json").read_bytes())
assert recipe["recipe"] == os.environ["GITHUB_SHA"]
build = json.loads((receipts/"build.json").read_bytes())
exe = build["executable"]
assert exe in build["assets"]
bundle = Path(exe["path"]).parents[2]
assert bundle == bundle.resolve(strict=True)
relative = bundle.relative_to(temp/"footage")
assert relative.parts[:2] == ("target", "clients")
assert relative.parts[-3:] == ("org.example.footage","macos","Footage.app")

expected = {
    str(Path(row["path"]).relative_to(bundle.parent)): row["sha256"]
    for row in build["assets"]
    if Path(row["path"]).is_relative_to(bundle)
}
archive = temp/"Footage.zip"
with ZipFile(archive,"x",ZIP_DEFLATED) as z:
    for p in sorted(bundle.rglob("*")):
        assert p.resolve(strict=True) == p
        if not p.is_dir():
            assert p.is_file() and stat.S_IMODE(p.stat().st_mode) & ~0o777 == 0
            name = str(p.relative_to(bundle.parent))
            assert name in expected
            z.write(p,name)
with ZipFile(archive) as z:
    assert sorted(z.namelist()) == sorted(expected)
    assert {p:sha256(z.read(p)).hexdigest() for p in expected} == expected

verify = ["/usr/bin/codesign","--verify","--deep","--strict","--verbose=2",str(bundle)]
with (receipts/"signature.log").open("xb") as log:
    status = subprocess.call(verify,stdout=log,stderr=subprocess.STDOUT,timeout=60)
with archive.open("rb") as f, (receipts/"Footage.json").open("x") as out:
    json.dump(dict(command=verify, exit=status, id=recipe,
                   relative=str(relative),
                   archive=file_digest(f,"sha256").hexdigest()),out,indent=2)
raise SystemExit(status)
