"""Give one XCTest runner a series of visits on one new simulator."""
import contextlib, ctypes, gzip, json, os, plistlib, re, shutil, signal, subprocess, sys, time, uuid
from pathlib import Path

import visit as v

command = ["xcodebuild", "-project", "Observe.xcodeproj", "-scheme", "Observe",
           "-derivedDataPath", v.home/"built", "-jobs", "1", "-parallel-testing-enabled", "NO",
           "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO", "-quiet"]


def build():
    v.run(*command, "-destination", "generic/platform=iOS Simulator", "build-for-testing", timeout=900)
    app, = (v.home/"built/Build/Products").glob("*-iphonesimulator/*.app")
    with (app/"Info.plist").open("rb") as f:
        info = plistlib.load(f)
    runner = dict(app=app, exe=app/info["CFBundleExecutable"], bundle=info["CFBundleIdentifier"])
    v.log("runner-build", **{k:str(p) for k,p in runner.items()}, sha256=v.sha(runner["exe"]))
    return runner


def documents(id, bundle):
    c = v.sim("get_app_container", id, bundle, "data", required=False)
    if not c: return None  # Xcode has not installed the runner yet.
    p = Path(c).resolve(strict=True)
    assert p.is_absolute() and p.is_dir() and id in p.parts, p
    return p/"Documents"


def file_in(p, home):
    assert p.is_file() and not p.is_symlink() and p.resolve(strict=True).parent == home.resolve(strict=True), p
    return p


def observe_runner(id, runner, row):
    get = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidpath
    get.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32]
    buf = ctypes.create_string_buffer(4096)
    assert row["app"] == runner["bundle"] and row["pid"] > 0 and get(row["pid"], buf, len(buf)) > 0, row
    exe = Path(os.fsdecode(buf.value)).resolve(strict=True)
    assert id in exe.parts and exe.parent.suffix == ".app", exe
    test = Path(row["test"]).resolve(strict=True)
    relative = test.relative_to(exe.parent)
    assert relative.parts[0] == "PlugIns" and relative.parent.suffix == ".xctest", test
    assert v.sha(exe) == v.sha(runner["exe"]) and v.sha(test) == v.sha(runner["app"]/relative)
    v.log("test-on-phone", exe=str(exe), sha256=v.sha(exe), plugin=v.sha(test), ready=row)


class Finger:
    def __init__(self, proc, run):
        self.proc, self.run = proc, run
        self.i = 0

    def wait(self, read, timeout, purpose, interval=0.2):
        by = time.monotonic() + timeout
        while True:
            answer = read()
            if answer is not None: return answer
            if self.proc.poll() is not None:
                raise RuntimeError(f"Xcode left before {purpose}, exit {self.proc.returncode}")
            if time.monotonic() > by: raise TimeoutError(purpose)
            time.sleep(interval)

    def read(self, file):
        if not file.exists(): return None
        row = json.loads(file_in(file, self.inbox).read_bytes())
        assert row["run"] == self.run
        return row

    def ready(self, id, runner):
        def greeted():
            root = documents(id, runner["bundle"])
            if root is not None:
                self.inbox = root/self.run
                return self.read(self.inbox/"ready.json")
        row = self.wait(greeted, 480, "installing the UI test", interval=2)
        observe_runner(id, runner, row)
        self.pid = row["pid"]

    def ask(self, bundle, trial):
        self.i += 1
        ticket = dict(trial, run=self.run, index=self.i, bundle=bundle)
        v.log("finger-asked", ticket=ticket)
        temp = self.inbox/f"ask-{self.i}.tmp"
        with temp.open("x") as f: json.dump(ticket, f)
        temp.rename(temp.with_suffix(".json"))
        result = self.inbox/f"seen-{self.i}.json"
        row = self.wait(lambda:self.read(result), 420, trial["visit"])
        assert row["index"] == self.i and row["visit"] == trial["visit"] and row["pid"] == self.pid
        v.log("finger-saw", receipt=row)
        return row

    def finish(self):
        self.ask("", dict(screen="stop", visit="last", story="", point=""))
        if self.proc.wait(timeout=180): raise RuntimeError(f"XCTest exit {self.proc.returncode}")


@contextlib.contextmanager
def one_finger(id, runner):
    run = str(uuid.uuid4())
    cmd = [*command, "-destination", "id="+id, "-test-timeouts-enabled", "NO",
           "test-without-building", "-only-testing:Observe/Observe/testScript"]
    with (v.results/"finger.log").open("xb") as f:
        v.log("xctest", run=run, argv=list(map(str,cmd)))
        p = subprocess.Popen(cmd, start_new_session=True, stdout=f, stderr=f,
                             env=dict(os.environ, TEST_RUNNER_CHECK_RUN=run))
        try:
            finger = Finger(p, run)
            finger.ready(id, runner)
            yield finger
            v.case = v.results
            finger.finish()
        finally:
            if p.poll() is None:
                os.killpg(p.pid, signal.SIGTERM)
                try: p.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(p.pid, signal.SIGKILL)
                    p.wait()

def screen_log(root):
    if not root.exists(): return []
    dest = v.case/"observed"
    dest.mkdir()
    for p in root.iterdir():
        if p.name.startswith("."): continue
        assert re.fullmatch(r"[0-9]{3}\.(?:json|png|txt)", p.name), p
        shutil.copyfile(file_in(p, root), dest/p.name)
    files = sorted(dest.glob("*.json"))
    for i,f in enumerate(files,1): assert int(f.stem) == i
    return [json.loads(p.read_bytes())["step"] for p in files]


def read_window(id, bundle, pid, trial):
    docs = documents(id, bundle)
    assert docs is not None
    if (docs/"events.jsonl").exists():
        shutil.copyfile(file_in(docs/"events.jsonl", docs), v.case/"app.jsonl")
    if not trial["trace"]: return
    # The diagnostic window samples the resting state one second after lift.
    time.sleep(1.3)
    data = file_in(docs/"touches.json", docs).read_bytes()
    r = json.loads(data)
    with gzip.open(v.case/"touches.json.gz", "xb") as f: f.write(data)
    v.log("window", pid=r["pid"], count=len(r["events"]), dropped=r["dropped"])
    assert (r["app"],r["pid"]) == (bundle,pid) and r["events"] and not r["dropped"]


def pickup_counts(folder):
    frames = [json.loads(p.read_bytes()) for p in sorted(folder.glob("*.json"))]
    def state(row):
        ids = {c["id"]: c for c in row["controls"] if c["id"]}
        return ids["pickup"]["value"], ids["delivery"]["label"]

    gestures = []
    for i, row in enumerate(frames):
        if row["step"] not in ("Tap", "Hold"):
            continue
        after, later = frames[i+1:i+3]
        assert row["id"] == "pickup" and after["step"] == "After pickup"
        assert all((folder / f"{n+1:03}.png").is_file() for n in (i, i+1))
        before, result, settled = map(state, [row, after, later])
        labels = {"1": "Collect at desk", "0": "Send by mail"}
        changed = result[0] != before[0] and labels[result[0]] == result[1]
        gestures.append(dict(kind=row["step"], aim=[row["x"],row["y"]],
                             before=before, result=result, later=settled, changed=changed,
                             consistent=all(labels[a]==b for a,b in [before, result, settled])))
    return gestures


def paired_visits(plan):
    for n,(mode,first) in enumerate(plan["order"]):
        kits = ["original", "toggle"]
        if first == "toggle":
            kits.reverse()
        cases = [("alpha","large"),("read-bound",plan["size"])]
        if (n // 2) % 2:
            cases.reverse()
        for app,category in cases:
            for side in kits:
                name = f"{app}-{side}"
                yield dict(kit=name, screen="delivery", story="pickup", point="tap",
                           trace=False, choice=mode, category=category, args=[], film=True,
                           visit=f"visit-{n+1}-{mode}-{name}")


def visit(id, finger, trial, installed):
    name = trial["kit"]
    bundle = v.apps[name]["id"]
    v.begin(trial["visit"])
    v.log("visit", plan=trial)
    if bundle in installed:
        v.sim("uninstall", id, bundle)
    v.install(id, name)
    installed.add(bundle)
    if "category" in trial:
        v.sim("ui", id, "content_size", trial["category"])
    pid, exe = v.launch(id, name, *trial["args"])
    film = v.film(id,"visit") if trial["film"] else contextlib.nullcontext()
    with film:
        try:
            row = finger.ask(bundle, trial)
        finally:
            steps = screen_log(finger.inbox/trial["visit"])
            read_window(id, bundle, pid, trial)
    assert v.verify_process(id, name, pid) == exe
    assert row["frames"] == len(steps)
    if not row.get("failed"):
        gestures = pickup_counts(v.case/"observed")
        assert [g["kind"] for g in gestures] == ["Tap"] * 4 + ["Hold"] * 2
        v.log("pickup", gestures=gestures)
    v.log("seen", steps=steps)
    return row.get("failed") or (None if steps and steps[-1]=="Done" else "Test ended early")


def main(group):
    plan = json.loads((v.home/"kit/visits.json").read_bytes())[group]
    trials = list(paired_visits(plan))
    assert 0 < len(trials) == len({t["visit"] for t in trials}) < 200
    built = build()
    failures = {}
    with v.phone(plan["version"], plan["model"]) as id, one_finger(id, built) as finger:
        installed = set()
        for trial in trials:
            problem = visit(id, finger, trial, installed)
            if problem: failures[trial["visit"]] = problem
            print("Visited", trial["visit"], problem or "", flush=True)
    if failures: raise RuntimeError(failures)


if __name__ == "__main__": main(*sys.argv[1:])
