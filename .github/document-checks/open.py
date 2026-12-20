"""Run from a fresh, private temp directory on a hosted Mac."""
import hashlib, io, json, stat, subprocess, sys, zipfile
from pathlib import Path

# signed-shelf from the release job at actions/runs/50673421835
RELEASE = "db74d08f6b033b68995e7105113c368454d96426b858c8b1ff543e873d68fafe"
HERE = Path(__file__).resolve().parent


def sha(data):
    return hashlib.sha256(data).hexdigest()


def check_files(bundle, expected):
    found = {}
    for path in bundle.rglob("*"):
        assert not path.is_symlink()
        if path.is_file():
            found[path.relative_to(bundle).as_posix()] = sha(path.read_bytes())
    assert expected == found, bundle.name


def unpack(apps, arms, release):
    pins = json.loads((HERE / "plain.json").read_bytes())
    receipt = {"artifact": RELEASE, "apps": {}}
    original = release.read_bytes()
    assert sha(original) == RELEASE
    with zipfile.ZipFile(io.BytesIO(original)) as artifact:
        for name in ("Shelf", "Hello"):
            arm = arms[name]
            folder = f"{arm}/{name}/"
            build = json.loads(artifact.read(folder + "build.json"))
            assert build["exit"] == 0 and build["product"] == pins[arm]
            info = json.loads(artifact.read(folder + "mac.json"))
            payload = artifact.read(folder + "signed.zip")
            bundle = apps / (name + ".app")
            exe = "MacOS/" + name
            tails = (exe, "Info.plist", "Resources/plan.bin", "_CodeSignature/CodeResources")
            with zipfile.ZipFile(io.BytesIO(payload)) as z:
                assert sum(not entry.is_dir() for entry in z.infolist()) == len(tails)
                for tail in tails:
                    dest = bundle / "Contents" / tail
                    entry = z.getinfo(dest.relative_to(apps).as_posix())
                    assert stat.S_ISREG(entry.external_attr >> 16)
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    with dest.open("xb") as out:
                        out.write(z.read(entry))
                    dest.chmod(0o755 if tail == exe else 0o644)
            check_files(bundle, info["files"])
            receipt["apps"][bundle.name] = {"arm": arm, "product": pins[arm], "zip": sha(payload), "files": info["files"]}
    return receipt


def verify(apps, receipt):
    for name, record in receipt["apps"].items():
        bundle = apps / name
        check_files(bundle, record["files"])
        subprocess.run(["codesign", "--verify", "--strict", bundle], check=True)


def with_switcher(steps, events, in_dock):
    visits = [(e["tabs"], e["returnedTo"]) for e in events if "returnedTo" in e]
    if "commandTab" not in steps:
        assert not visits
        return steps
    if in_dock:
        assert visits.pop() == (1, "shelf")
    assert visits and visits[-1] == (len(visits), "shelf" if in_dock else "hello")
    assert visits[:-1] == [(n, "other") for n in range(1, len(visits))]
    i = steps.index("commandTab")
    resumed = ["resumeHello"] * (len(visits) - 1)
    warm = ["warmHello"] if in_dock else []
    return steps[:i] + resumed + warm + steps[i:]


def main(mode, shelf_arm, hello_arm, path, observer, results_dir):
    apps = Path.cwd()
    results = Path(results_dir)
    receipt = unpack(apps, {"Shelf": shelf_arm, "Hello": hello_arm}, Path(path))
    receipt["visit"] = mode
    receipt["probe"] = sha(Path(observer).read_bytes())
    verify(apps, receipt)
    (results / "opened.json").write_text(json.dumps(receipt))
    train = apps / "Train.txt"
    text = b"Last train at six.\n"
    train.write_bytes(text)
    policy = "regular" if shelf_arm == "both" else "accessory"
    log = results / "states.ndjson"
    with log.open("xb") as states:
        step = subprocess.run([observer, apps, train, policy, mode, shelf_arm, results], timeout=150, stdout=states)
    verify(apps, receipt)
    assert train.read_bytes() == text, "opened file changed"
    step.check_returncode()
    events = [json.loads(line) for line in log.read_bytes().splitlines()]
    case = "beforeSizes" if mode == "sizes" and shelf_arm == "stock" else mode
    expected = json.loads((HERE / "scenes.json").read_bytes())[case]
    expected = with_switcher(expected, events, policy == "regular")
    actual = [e["settled"] for e in events if "settled" in e]
    assert actual == expected, (case, actual, expected)
    assert events[-1] == {"finished": True}
    if mode in ("sizes", "files", "main"):
        receipt["film"] = {f: sha((results/f).read_bytes()) for f in ("draw.ndjson", "bands.bin")}
    (results / "finished.json").write_text(json.dumps({"states": sha(log.read_bytes()), **receipt}))


if __name__ == "__main__":
    main(*sys.argv[1:])
