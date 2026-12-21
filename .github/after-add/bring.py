"""Assemble only the files needed for this visit."""
import hashlib, json, subprocess as sp, sys, tempfile, urllib.request, zipfile
from pathlib import Path

plan = json.loads(Path("inputs.json").read_bytes())

def sha(file):
    with file.open("rb") as f:
        return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()

def receive(member, dest, stream):
    r = plan["outputs"][member]
    dest.parent.mkdir(parents=True, exist_ok=True)
    left = r["size"]
    with dest.open("xb") as f:
        while left:
            block = stream.read(min(left, 1 << 20))
            assert block
            left -= len(block)
            f.write(block)
    assert not stream.read(1) and sha(dest) == "sha256:" + r["sha256"], member
    print(member, r["size"])

def unpack(source, archive, dest):
    pin = source["origin"]
    assert archive.stat().st_size == pin["size_in_bytes"]
    assert sha(archive) == pin["digest"]
    with zipfile.ZipFile(archive) as z:
        for member, relative in source["pairs"].items():
            assert z.namelist().count(member) == 1
            with z.open(member) as f:
                receive(relative, dest / relative, f)

def collect(dest):
    dest.mkdir()
    with tempfile.TemporaryDirectory() as temp:
        for source in plan["sources"]:
            pin = source["origin"]
            endpoint = "repos/expo/exact/actions/artifacts/" + str(pin["id"])
            record = json.loads(sp.check_output(["gh", "api", endpoint]))
            for key in ("name", "digest", "expired", "size_in_bytes", "workflow_run"):
                assert pin[key] == record[key], key
            file = Path(temp) / str(pin["id"])
            with file.open("xb") as out:
                sp.run(["gh", "api", endpoint + "/zip"], check=True, stdout=out, stderr=sp.DEVNULL)
            unpack(source, file, dest)
    for url, item in plan["extra"].items():
        with urllib.request.urlopen(url, timeout=60) as f:
            receive(item["dest"], dest / item["dest"], f)
    assert set(plan["outputs"]) == {str(p.relative_to(dest)) for p in dest.rglob("*") if p.is_file()}

if __name__ == "__main__":
    collect(Path(sys.argv[1]))
