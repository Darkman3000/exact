"""Run from a fresh, private temp directory on a hosted Mac."""
import hashlib, io, json, re, stat, subprocess, sys, time, zipfile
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


def crash_for(folder, name, pid, uuid):
    for path in folder.glob(f"{name}-*.ips"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            meta, body = path.read_text().split("\n", 1)
            if json.loads(meta).get("slice_uuid", "").lower() != uuid:
                continue
            report = json.loads(body)
        except (ValueError, FileNotFoundError):
            continue  # ReportCrash may still be writing it.
        if report.get("pid") != pid or report.get("procName") != name:
            continue
        images = report["usedImages"]
        assert images[0]["uuid"].lower() == uuid and images[0]["name"] == name
        index = report["faultingThread"]
        assert isinstance(index, int) and 0 <= index < len(report["threads"])
        frames = []
        for frame in report["threads"][index]["frames"]:
            image = images[frame["imageIndex"]]
            frames.append({
                "image": image.get("name"), "uuid": image.get("uuid"),
                "offset": frame["imageOffset"], "symbol": frame.get("symbol"),
            })
        return {"signal": report["exception"]["signal"], "frames": frames}


def run_probe(command, results, states):
    with subprocess.Popen(command, stdout=states) as process:
        try:
            code = process.wait(timeout=150)
        except subprocess.TimeoutExpired:
            process.kill()
            raise
    if code < 0:
        exe = Path(command[0])
        match = re.fullmatch(
            r"UUID: ([A-Fa-f0-9-]{36}) \(arm64\) " + re.escape(str(exe)),
            subprocess.check_output(["dwarfdump", "--uuid", exe], text=True).strip(),
        )
        assert match
        uuid = match[1].lower()
        folder = Path.home() / "Library/Logs/DiagnosticReports"
        until = time.monotonic() + 15
        while True:
            report = crash_for(folder, exe.name, process.pid, uuid)
            if report is not None or time.monotonic() >= until:
                break
            time.sleep(0.2)
        # Keep only the faulting call stack from this exact executable.
        crash = {"exit": code, "pid": process.pid, "uuid": uuid, "report": report}
        with (results / "crash.json").open("x") as f:
            json.dump(crash, f)
    return subprocess.CompletedProcess(command, code)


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
        step = run_probe([observer, apps, train, policy, mode, shelf_arm, results], results, states)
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
