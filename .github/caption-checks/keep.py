"""Save the probes just before each in-tree test would send them to simctl."""
import hashlib
import json
import os
import stat
import zipfile
from pathlib import Path

import subprocess as sp
from compare import base, state, product, version, out
from receipts import logged, read, sha, write

here = Path(__file__).resolve().parent
probes = here/"probes"
releases = here/"signed"
reference = here/"reference"
spec = json.loads((here/"stage.json").read_bytes())


def original(name):
    p = Path("apple/tool/tests",name+".rs")
    return p.read_text()


def test_source():
    t = spec["recipe"]
    cal = original("date_picker").split(t["calName"])[1]
    cal = cal.split('\n    let sim = Simulator::create().unwrap();')[1]
    cal = cal.split('\n        simctl(&["install"')[0]
    button = original("button_metrics").split(t["buttonName"])[1].split('\n    let owned;')[0]
    builds = t["head"] + cal + t["mid"] + button + t["end"]
    stock = (reference/"apple/tool/tests/button_metrics.rs").read_text()
    stock = stock.split(t["buttonName"])[1].split('\n    let owned;')[0]
    assert stock.count(t["repo"])==1
    return builds + t["header"] + stock.replace(t["repo"],t["saved"]) + t["end"].replace("ButtonProbe","Before")


def contents(d):
    hashes = {}
    for p in sorted(d.rglob("*")):
        assert p.resolve(strict=True) == p
        if p.is_file():
            assert not stat.S_IMODE(p.stat().st_mode) & ~0o777
            hashes[str(p.relative_to(d))] = sha(p)
        else: assert p.is_dir()
    return hashes


def verify():
    assert not state()
    assert contents(reference)==spec["reference"]
    assert all(sha(Path(k))==v for k,v in spec["files"].items())
    assert hashlib.sha256(test_source().encode()).hexdigest()==spec["built_test"]


def read_the_reference():
    reference.mkdir()
    for path in spec["reference"]:
        target=reference/path
        target.parent.mkdir(parents=True,exist_ok=True)
        with target.open("xb") as f:sp.run(["git","show",base+":"+path],check=True,stdout=f)
    os.environ["REFERENCE"]=str(reference)
    verify()


def keep():
    read_the_reference()
    probes.mkdir()
    releases.mkdir()
    os.environ["PROBES"] = str(probes)
    temp = Path("apple/tool/tests/save_the_probes.rs")
    source = test_source().encode()
    assert temp.resolve() == Path.cwd()/temp
    with temp.open("xb") as f: f.write(source)
    try:
        assert state() == "?? "+str(temp)
        log = out/"prepare.log"
        logged(log,"cargo","test","--locked","--offline","-p","exact-apple-tool",
               "--test",temp.stem,"--","--test-threads=1",timeout=2400)
        assert "ok. 3 passed; 0 failed; 0 ignored" in log.read_text()
    finally:
        assert temp.read_bytes()==source and temp.resolve()==Path.cwd()/temp
        temp.unlink()
        verify()

    assert {f.name for f in probes.iterdir()} == {"Before","ButtonProbe","calendar","wrong-day"}
    for arm in ("calendar","wrong-day"):
        bundle = probes/arm/"Calendar.app"
        logged(out/(arm+".log"), "codesign","--verify","--strict",str(bundle),timeout=60)
    files = contents(probes)
    with zipfile.ZipFile(releases/"apps.zip","x",zipfile.ZIP_DEFLATED) as z:
        for path in files:z.write(probes/path,path)
    write(releases/"tested.json",dict(spec=spec, files=files, archive=sha(releases/"apps.zip"),
        product=product, version=version, built_by=os.environ["GITHUB_SHA"]))


if __name__=="__main__": keep()
