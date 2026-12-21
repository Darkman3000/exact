"""Identify each signed Notes app without installing or running it."""
import hashlib
import io
import json
import plistlib
import re
import sys
import zipfile
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

KIT = Path(__file__).resolve().parent
sys.path.insert(0, str(KIT))
from notes import CASES, TEMP, contract, record, sha
from product import unpack


def digest(stream):
    value = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1 << 20), b""):
        value.update(chunk)
    return value.hexdigest()


def matches(actual, expected, name):
    if actual != expected:
        raise ValueError(f"{name} differs from the build of First Notes")


def embedded_plan(executable, receipt, expected):
    """Locate the independently compiled screen in the actual app binary."""
    matches(receipt["build"]["compat"]["embedded"]["plan"], expected, "embedded plan")
    binary = executable.read_bytes()
    size = expected["bytes"]
    offsets = [m.start() for m in re.finditer(b"EXPL", binary)
               if hashlib.sha256(binary[m.start():m.start()+size]).hexdigest() == expected["sha256"]]
    matches(len(offsets), 1, "copies of the expected screen")
    return dict(offset=offsets[0], **expected)


def manifest(value):
    bundle = value["id"]
    assert re.fullmatch("com[.]example[.]first-notes-[0-9a-f]{6}", bundle), bundle
    matches(value["app"]["id"], bundle, "app.id")
    return value | dict(id="", app=value["app"] | dict(id=""))


class Release:
    def __init__(self, z, pin, recipe):
        matches(len(z.infolist()), len(set(z.namelist())), "member count")
        self.z, self.pin = z, pin
        matches(z.read("recipe").decode().strip(), recipe, "build script")
        matches(z.read("product").decode().strip(), f'{pin["commit"]} {pin["tree"]}', "SDK")
        matches({p for p in z.namelist() if p.endswith("/app.zip")},
                {f"{a}-{b}/app.zip" for a, b in CASES}, "the six signed releases")
        self.config = json.loads(z.read("name-ios/app.json"))
        self.manifest = manifest(self.config)
        self.launcher = json.loads(z.read("plain-disabled/inputs.json"))["exact.mjs"]
        assert re.fullmatch("[0-9a-f]{64}", self.launcher)

    def digest(self, name):
        with self.z.open(name) as f:
            return digest(f)

    def command(self, folder, args):
        cmd = json.loads(self.z.read(folder + "/command.json"))
        for name in ("stdout", "stderr"):
            matches(self.digest(folder + "/" + name), cmd[name], f"{folder} {name}")
        matches(cmd["exit"], 0, f"{folder} exit code")
        matches(cmd["command"], args, f"{folder} command")
        assert cmd["end"] >= cmd["start"]
        return cmd["start"], cmd["end"]

    @contextmanager
    def app(self, case):
        name = "-".join(case)
        def read(path):
            return json.loads(self.z.read(f"{name}/{path}"))
        files = {n: sha(KIT/n) for n in ("app.ts", "app.test.contract")} | {
            "app.contract": hashlib.sha256(contract(*case).encode()).hexdigest(),
            "app.json": self.digest("name-ios/app.json"),
            "exact.mjs": self.launcher}
        matches(read("inputs.json"), files, f"{name} inputs")
        cli = ["bun", "exact.mjs"]
        times = [t for cmd, args in [
            ("types", "contract types app.contract -o app.contract.d.ts"),
            ("compile", "contract build app.contract --json"),
            ("release", "ios --no-install --release --rebuild --json"),
        ] for t in self.command(f"{name}/{cmd}", [*cli, *args.split()])]
        matches(times, sorted(times), f"{name} build order")
        matches(read("compile/stdout"), [], f"{name} diagnostics")
        result, built = read("release/stdout"), read("app.json")
        matches([result[k] for k in ("target", "trust", "signing")],
                ["ios-simulator", "production", "ad-hoc"], f"{name} release")
        assert "installed" not in result
        matches(built["file"], Path(result["path"]).name, "release CLI app")
        matches(built["product"], self.pin["commit"], "release stamp")
        matches(built["case"], name, "screen")
        archive = self.z.read(name + "/app.zip")
        matches(hashlib.sha256(archive).hexdigest(), built["archive"], "app archive")
        with TemporaryDirectory(dir=TEMP) as tmp:
            app = unpack(io.BytesIO(archive), Path(tmp)/"copy", built["members"])
            matches(app.name, built["file"], "app filename")
            info = plistlib.loads((app/"Info.plist").read_bytes())
            matches(info["CFBundleExecutable"], built["name"], "executable")
            assert built["name"] and built["name"] == Path(built["name"]).name
            matches(sha(app/built["name"]), built["exe"], "compiled app")
            matches(info["CFBundleIdentifier"], built["id"], "bundle")
            matches(info["CFBundleIdentifier"], self.config["id"], "bundle in app.json")
            matches(info["ExactCommit"], built["product"], "clean SDK")
            assert info["ExactCommitDirty"] is False and info["ExactBuildKind"] == "release"
            assert not list(app.rglob("*.xctest"))
            matches(json.loads((app/"receipt.json").read_bytes()), built["receipt"], "embedded receipt")
            plan = embedded_plan(app/built['name'], built['receipt'], self.pin['screens'][name])
            yield app, dict(case=name, inputs=files, built=built, plan=plan)


@contextmanager
def releases(arm):
    pins = json.loads((KIT/"builds.json").read_bytes())
    pin = pins["arms"][arm]
    file = KIT.parent/"archives"/(arm + ".zip")
    matches(file.stat().st_size, pin["bytes"], "artifact size")
    with file.open("rb") as f:
        matches(digest(f), pin["sha256"], "GitHub artifact")
    with zipfile.ZipFile(file) as z:
        yield Release(z, pin, pins["revision"])


def verify():
    configs, apps = [], {}
    for arm in ("release", "review"):
        with releases(arm) as r:
            configs.append(r.manifest)
            apps[arm] = {}
            for case in CASES:
                with r.app(case) as (_, facts):
                    built = facts["built"]
                    apps[arm][facts["case"]] = dict(inputs=facts["inputs"], bundle=built["id"], plan=facts["plan"],
                                                   executable=built["exe"], app=built["archive"])
    matches(*configs, "manifest apart from the scaffold’s new app ID")
    record(KIT.parent/"selection.json", dict(manifest=configs[0], apps=apps))


if __name__ == "__main__":
    verify()
