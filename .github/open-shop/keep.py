"""Keep only archives that Exact put in this job's empty store."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tarfile


def hash_stream(reader):
    digest = hashlib.sha256()
    while part := reader.read(1 << 20):
        digest.update(part)
    return digest.hexdigest()


def regular(path):
    s = path.lstat()
    if not stat.S_ISREG(s.st_mode):
        raise ValueError(f"Unexpected file type at {path.name}")
    return s.st_size


def candidates(store):
    keys = sorted(p.name for p in store.iterdir() if re.fullmatch("[a-f0-9]{64}", p.name))
    if not keys or len(keys) > 256:
        raise ValueError(f"{len(keys)} catalogue entries")
    total, files = 0, {}
    for key in keys:
        directory = store / key
        if directory.is_symlink() or not directory.is_dir():
            raise ValueError(f"Not a catalogue directory: {key}")
        archive, record = directory / "archive.a", directory / "sha256"
        size = regular(archive)
        total += size
        if total > 8 << 30 or regular(record) != 129:
            raise ValueError(f"Catalogue entry {key} exceeds its size limit")
        with archive.open("rb") as f:
            if f.read(8) != b"!<arch>\n":
                raise ValueError(f"{key} is not a static library")
            f.seek(0)
            digest = hash_stream(f)
        expected = f"{key}\n{digest}".encode()
        if record.read_bytes() != expected:
            raise ValueError(f"{key} does not match the store receipt")
        files[f"{key}/archive.a"] = {"size": size, "sha256": digest}
        files[f"{key}/sha256"] = {"size": len(expected), "sha256": hashlib.sha256(expected).hexdigest()}
    return files


def pack(store, output, revision):
    if store.resolve(strict=True) != store:
        raise ValueError("Unexpected catalogue path")
    files = candidates(store)
    scratch = output.with_suffix(".writing")
    if output.exists():
        raise FileExistsError(output)
    scratch.mkdir()
    path = scratch / "store.tar.gz"
    with tarfile.open(path, "x:gz", compresslevel=2) as tar:
        for name, details in files.items():
            info = tarfile.TarInfo(name)
            info.size = details["size"]
            with (store / name).open("rb") as f:
                tar.addfile(info, f)

    with tarfile.open(path, "r|gz") as tar:
        seen = set()
        for entry in tar:
            if not entry.isfile() or entry.name in seen or entry.name not in files:
                raise ValueError(f"Unexpected catalogue member {entry.name}")
            with tar.extractfile(entry) as f:
                if hash_stream(f) != files[entry.name]["sha256"]:
                    raise ValueError(f"{entry.name} changed while packing")
            seen.add(entry.name)
        if seen != set(files):
            raise ValueError("Missing catalogue entries")

    with path.open("rb") as f:
        manifest = dict(product=revision, files=files, sha256=hash_stream(f))
    (scratch / "manifest.json").write_text(json.dumps(manifest))
    scratch.rename(output)


if __name__ == "__main__":
    temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    pack(temp / "catalogue", temp / "archives", [os.environ["PRODUCT"], os.environ["TREE"]])
