"""Keep the app that the release CLI signed, including file modes."""
import hashlib
import shutil
import stat
import zipfile
from pathlib import Path


def inventory(bundle):
    result = {}
    for p in sorted([bundle, *bundle.rglob("*")]):
        name = p.relative_to(bundle.parent).as_posix()
        mode = p.lstat().st_mode
        assert not mode & 0o7000 and not p.is_symlink(), p
        if stat.S_ISDIR(mode):
            result[name + "/"] = dict(mode=mode, size=0)
        else:
            assert stat.S_ISREG(mode), p
            result[name] = dict(mode=mode, size=p.stat().st_size,
                                sha256=hashlib.sha256(p.read_bytes()).hexdigest())
    return result


def pack(archive, bundle):
    members = inventory(bundle)
    with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED) as z:
        for name in members:
            z.write(bundle.parent / name, name)
    assert members == inventory(bundle)
    return members


def unpack(archive, target, members):
    target.mkdir()
    directories = []
    with zipfile.ZipFile(archive) as z:
        assert len(z.namelist()) == len(members) and set(z.namelist()) == set(members)
        for name, expect in members.items():
            path = target / name
            info = z.getinfo(name)
            assert info.file_size == expect["size"]
            assert path.resolve().is_relative_to(target.resolve()) and path.resolve() != target.resolve()
            assert path.relative_to(target).as_posix() == name.rstrip("/") and ".." not in Path(name).parts
            mode = info.external_attr >> 16
            assert mode == expect["mode"] and not mode & 0o7000
            if name.endswith("/"):
                assert stat.S_ISDIR(mode)
                path.mkdir()
                directories.append((path, mode))
            else:
                assert stat.S_ISREG(mode)
                with z.open(info) as inp, path.open("xb") as out:
                    shutil.copyfileobj(inp, out)
                path.chmod(stat.S_IMODE(mode))
    for path, mode in reversed(directories):
        path.chmod(stat.S_IMODE(mode))
    bundle, = target.iterdir()
    assert bundle.suffix == ".app" and inventory(bundle) == members
    return bundle
