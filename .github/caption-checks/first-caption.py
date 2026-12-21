"""Check the Swift signatures before running the two native tests on one new phone."""
from difflib import unified_diff
import json, os, re, subprocess as sp, sys, uuid
from contextlib import contextmanager
from pathlib import Path
from receipts import logged, read, write, sha
from cold import fresh_phone, devices, PHONE

base = os.environ["BASE"]
version = os.environ["IOS_VERSION"]
out = Path(os.environ["RUNNER_TEMP"])/"readings"
sku = Path("apple/tool/simulator-pin.json")
product = os.environ["PRODUCT"] + " " + os.environ["TREE"]

def state():
    assert read("git","log","-1","--format=%H %T") == product
    return read("git","status","--porcelain","-uall")

def preflight():
    assert not state()
    files=read("git","diff","--name-only",base,"HEAD","--","*.swift").splitlines()
    assert len(files)>=7
    for p in files:
        assert Path(p).resolve(strict=True)==Path.cwd()/p
    write(out/"inputs.json",{p:sha(Path(p)) for p in files})
    with (out/"swift.patch").open("xb") as f:
        for p in files:
            data=sp.check_output(["xcrun","swift-format","format",p])
            original=Path(p).read_text().splitlines(keepends=True)
            updated=data.decode().splitlines(keepends=True)
            lines=unified_diff(original,updated,"a/"+p,"b/"+p)
            f.write("".join(lines).encode())

    sdk=("xcrun","--sdk","iphonesimulator")
    common=[*sdk,"swiftc","-typecheck","-parse-as-library","-swift-version","5","-sdk",
            read(*sdk,"--show-sdk-path"),"apple/glass/ButtonMetrics.swift"]
    date=["-D","DATE_METRICS","apple/scene/PickerValue.swift","apple/swift/PickerButton.swift",
          "apple/swift/DatePicker.swift","apple/tool/tests/CalendarProbe.swift"]
    styled=["-D","BUTTON_METRICS","apple/glass/ButtonConfiguration.swift"]
    probe=["apple/glass/ButtonEnvironment.swift","apple/tool/tests/buttons/Startup.swift",
           "apple/tool/tests/buttons/Probe.swift"]
    problems=[]
    for name,target,sources in [
        ("button",26,styled+probe), ("date",16,date), ("both",26,date+styled),
    ]:
        try:
            logged(out/f"{name}.log",*common,"-target",f"arm64-apple-ios{target}.0-simulator",
                   *sources,timeout=180)
        except sp.CalledProcessError:
            problems.append(name)
    assert not state() and not problems, problems

@contextmanager
def choose_test_os():
    assert version in ("26.5","27.2") and not state()
    original=sku.read_bytes()
    shipped=b"com.apple.CoreSimulator.SimRuntime.iOS-26-5"
    runtime=shipped.decode().replace("26-5",version.replace(".","-"))
    assert json.loads(original)==dict(runtime=shipped.decode(),device_type=PHONE)
    chosen=original.replace(shipped,runtime.encode())
    write(out/"test-phone.json",dict(shipped=json.loads(original),tested=json.loads(chosen)))
    assert sku.resolve()==Path.cwd()/sku
    try:
        if chosen!=original: sku.write_bytes(chosen)
        yield runtime
    finally:
        assert state()==("M "+str(sku) if chosen!=original else "")
        assert sku.read_bytes()==chosen
        if chosen!=original: sku.write_bytes(original)
        assert not state()

def tests():
    cases=[
        ("button_metrics","button_metrics_match_independent_controls_before_mount"),
        ("date_picker","empty_day_is_unselected_until_chosen"),
    ]
    cmd=["cargo","test","--locked","--offline","-p","exact-apple-tool"]
    problems=[]
    with choose_test_os() as runtime:
        logged(out/"compile.log",*cmd,"--no-run","--test","button_metrics","--test","date_picker",timeout=2400)
        others={uuid.UUID(d["udid"]) for group in devices().values() for d in group}
        with fresh_phone(out/"phone",runtime,others) as unit:
            os.environ["EXACT_TEST_BOOTED_SIMULATOR"]=unit
            for test,case in cases:
                path=out/f"tested-{test}.log"
                try:
                    logged(path,*cmd,"--test",test,"--","--exact","--ignored","--show-output",
                           "--test-threads=1",case,timeout=1200)
                    s=path.read_text()
                    assert re.findall(r"^test (\S+) \.\.\. ok$",s,re.M)==[case]
                    assert "1 passed; 0 failed; 0 ignored;" in s
                except (sp.CalledProcessError,AssertionError):
                    problems.append(case)
    assert not problems, problems

if __name__=="__main__":
    dict(preflight=preflight,tests=tests)[sys.argv[1]]()
