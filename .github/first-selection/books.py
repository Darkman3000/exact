"""Keep the selected signed bundles and their receipts."""
import sys, subprocess as sp, hashlib, json, re
from pathlib import Path
from zipfile import ZipFile

root = Path(__file__).resolve().parent/"visit"
pin = json.loads((root/"test/release.json").read_bytes())
id = pin["id"]
assert type(id) is int
endpoint=f"repos/expo/exact/actions/artifacts/{id}"

def download():
    item=json.loads(sp.check_output(["gh","api",endpoint]))
    run=item["workflow_run"]
    assert (run["head_sha"],run["id"]) == (pin["recipe"],pin["run"])
    assert item["digest"]==pin["digest"] and item["name"]=="the-two-books"
    p=root.parent/"original.zip"
    with p.open("xb") as f:
        sp.run(["gh","api",endpoint+"/zip"],check=True,stdout=f,stderr=sp.DEVNULL)
    assert p.stat().st_size==item["size_in_bytes"]
    return p

def collect(archive):
    def sha(p):
        with p.open("rb") as f: return hashlib.file_digest(f,"sha256").hexdigest()
    assert "sha256:"+sha(archive)==pin["digest"]
    files={}
    def check(name,digest):
        assert files.setdefault(name,digest)==digest
    for key,r in pin["apps"].items():
        assert re.fullmatch("(?:stock|date)/(?:loans|delivery)",key)
        arm=key.split("/")[0]
        check(arm+"/product.json", r["context"])
        check(key+"/Loans.zip", r["zip_sha256"])
        check(key+"/app.contract", r["contract"])
        check(key+"/app.json", r["manifest"])
    with ZipFile(archive) as z:
        for name,digest in files.items():
            assert z.namelist().count(name)==1
            dest=root/"sealed"/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            with dest.open("xb") as f: f.write(z.read(name))
            assert sha(dest)==digest

if __name__ == "__main__":
    collect(download())
