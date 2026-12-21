"""Choose or dismiss an item while the insertion point is in the first line."""
import contextlib, os, plistlib, re, shutil, traceback
import visit as v

command = ["xcodebuild", "-project", "Observe.xcodeproj", "-scheme", "Observe",
           "-derivedDataPath", v.home/"built", "-jobs", "1", "-parallel-testing-enabled", "NO",
           "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO", "-quiet"]

def runner():
    v.run(*command, "-destination", "generic/platform=iOS Simulator", "build-for-testing", timeout=900)
    apps = list((v.home/"built/Build/Products").glob("*-iphonesimulator/*.app"))
    bundle, = apps
    with (bundle/"Info.plist").open("rb") as f: info = plistlib.load(f)
    v.log("finger", bundle=info["CFBundleIdentifier"], sha256=v.sha(bundle/info["CFBundleExecutable"]))
    return info["CFBundleIdentifier"]

def documents(id, bundle):
    return v.Path(v.sim("get_app_container", id, bundle, "data"))/"Documents"

def take_run(id, bundle, name):
    source = documents(id, bundle)/name
    dest = v.case/"observed"
    dest.mkdir()
    for p in sorted(source.iterdir()):
        assert p.resolve(strict=True).parent == source.resolve(strict=True)
        assert re.fullmatch(r"[0-9]{3}\.(?:png|json|txt)",p.name) and p.is_file()
        shutil.copyfile(p,dest/p.name)
    rows=[v.json.loads(p.read_bytes())["step"] for p in sorted(dest.glob("*.json"))]
    v.log("story", steps=rows)
    return rows

def see(id, bundle, page, story):
    name = page+"-"+story.lower()
    v.begin(name)
    app = v.install(id, page)
    pid, exe = v.launch(id, page, *(["-screen","note"] if page=="ordinary" else []))
    os.environ.update(TEST_RUNNER_ACCOUNT_APP=app, TEST_RUNNER_VISIT=name, TEST_RUNNER_STORY=story)
    recording = v.film(id,"writing") if story in ("Photo","dismiss") else contextlib.nullcontext()
    try:
        with recording:
            v.run(*command,"-destination","id="+id,"test-without-building",
                  "-only-testing:Observe/Observe/testScript",timeout=480)
    finally:
        # Keep the observed screen even if Xcode stopped mid-visit.
        try: rows=take_run(id, bundle, name)
        finally:
            if page=="ordinary":
                events=documents(id,app)/"events.jsonl"
                if events.is_file(): shutil.copyfile(events,v.case/"app.jsonl")
    assert rows and rows[-1]=="Done", rows
    assert v.verify_process(id, page, pid) == exe

if __name__=="__main__":
    finger=runner()
    missing=[]
    with v.phone("26.5") as id:
        for i,story in enumerate(("Photo","dismiss","Dictation","blank")):
            for page in (("ordinary","note") if i%2==0 else ("note","ordinary")):
                try: see(id,finger,page,story)
                except Exception:
                    missing.append((page,story))
                    v.log("failed",reason=traceback.format_exc())
    if missing: raise RuntimeError(f"Check the logs for {missing}")
