"""Keep each region’s signed app as soon as it builds."""
import shutil
import json,os,plistlib,re,subprocess as sp,sys,time,traceback
from pathlib import Path
from appkit import archive
from receipts import logged, read, sha, write

tmp=Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
src=Path(os.environ["GITHUB_WORKSPACE"]).resolve(strict=True)
here=Path(__file__).resolve(strict=True).parent
root=here/"inputs"
phase=os.environ["READINGS"]
assert phase in ("release","traced")
out=tmp/"built"/phase
tool=src/"target/debug/exact-apple-tool"
ready=out/"tools/ready.json"
product=os.environ["PRODUCT"]+" "+os.environ["TREE"]
recipe=os.environ["GITHUB_SHA"]
groups=json.loads((here/"issues.json").read_bytes())


def source_clean():
    assert src==Path.cwd()
    assert read("git","log","-1","--format=%H %T")==product
    assert not read("git","status","--porcelain","-uall")


def files(folder):
    result={}
    for p in folder.rglob("*"):
        assert p.resolve(strict=True)==p
        if p.is_file():result[str(p.relative_to(folder))]=sha(p)
        else:assert p.is_dir()
    return result


def verify_kit():
    known={"appkit.py":os.environ["MAC"]+":.github/window-checks/appkit.py",
           "ts-tools.sh":os.environ["MAC"]+":.github/window-checks/ts-tools.sh",
           "receipts.py":os.environ["CONSOLE"]+":.github/date-face/capture.py"}
    tree=recipe+":.github/look-again"
    for path in sp.check_output(["git","ls-tree","-rz","--name-only",tree]).split(b"\0"):
        if path:
            rel=path.decode()
            assert re.fullmatch(r"[a-z./0-9-]+",rel) and rel not in known
            known[rel]=tree+"/"+rel
    found=files(here)
    assert found.keys()==known.keys()
    for name,where in known.items():
        assert (here/name).read_bytes()==sp.check_output(["git","show",where])
    return found


def prepare():
    source_clean()
    kit=verify_kit()
    assert set(p.name for p in root.iterdir())==set(sum(groups.values(),[]))
    logged(ready.parent/"bun.log","bun","install","--frozen-lockfile",timeout=300)
    logged(ready.parent/"deps.log","cargo","fetch","--locked",timeout=900)
    logged(ready.parent/"tool.log","cargo","build","--locked","--offline","-p","exact-apple-tool",timeout=2400)
    source_clean()
    assert kit==verify_kit()
    write(ready,dict(product=product,recipe=read("git","log","-1","--format=%H %T",recipe),
                     tool=sha(tool),kit=kit))


def build_one(dest,app,literal_command):
    original=json.loads((app/"app.json").read_bytes())
    manifest=original["app"]
    cwd=app if literal_command else src
    args=[str(tool),"build","simulator","core"]
    if not literal_command:args.append("--manifest-id")
    args.extend(["--app",str(app/"app.contract")])
    mark=dict(tool=sha(tool),cwd=str(cwd),argv=args,case=app.name,files=files(app),ready=sha(ready),
              load=os.getloadavg(),start=time.time())
    write(dest/"request.json",mark)
    report=dest/"product.json"
    with report.open("xb") as output,(dest/"build.log").open("xb") as errors:
        proc=sp.run(args,cwd=cwd,stdout=output,stderr=errors,timeout=3600)
    write(dest/"exit.json",dict(code=proc.returncode,end=time.time()))
    proc.check_returncode()
    doc=json.loads(report.read_bytes())
    assert doc["exit_code"]==0 and doc["verdict"]=="pass"
    p=doc["result"]
    bundle=Path(p["bundle"]).resolve(strict=True)
    data=plistlib.loads((bundle/"Info.plist").read_bytes())
    binary=Path(p["executable"]).resolve(strict=True)
    assert (src in binary.parents or app in binary.parents) and binary.parent==bundle
    assert data["CFBundleExecutable"]==binary.name and binary.stat().st_size==p["executable_bytes"]
    identifier=data["CFBundleIdentifier"]
    assert identifier==p["identifier"] and re.fullmatch(r"[0-9a-zA-Z.-]+",identifier)
    if not literal_command:assert (identifier,binary.name)==(manifest["id"],manifest["name"])
    observed=b"Could not save the view readings" in binary.read_bytes()
    write(dest/"measurements.json",dict(marker=observed,mode=phase,tree=product,
                                       base=os.environ["SOURCE_RELEASE"]))
    assert observed==(phase=="traced"), "wrong executable for this reading"
    archive(bundle,dest)
    uuid,=read("dwarfdump","--uuid",binary).splitlines()
    write(dest/"shipped.json",dict(zip=sha(dest/(bundle.stem+".zip")),id=identifier,
        app=bundle.name,exe=binary.name,arch=read("lipo","-archs",binary),uuid=uuid.split()[1],
        sdk=read("xcrun","vtool","-show-build",binary),size=read("xcrun","size","-m",binary),
        plistName=data.get("CFBundleName"),files=files(bundle),request=sha(dest/"request.json")))


def build_group(issue):
    data=json.loads(ready.read_bytes())
    assert data["recipe"].split()[0]==recipe and data["product"]==product
    folder=out/issue
    folder.mkdir()
    missing={}
    for case in groups[issue]:
        print(case,flush=True)
        dest=folder/case
        dest.mkdir()
        def check():
            source_clean()
            assert data["kit"]==verify_kit() and data["tool"]==sha(tool)
        try:
            check()
            sample=tmp/"example"/phase/case
            shutil.copytree(root/case,sample)
            assert files(root/case)==files(sample)
            try:build_one(dest,sample,issue=="4943")
            finally:check()
        except Exception:
            missing[case]=traceback.format_exc()
            print(missing[case],flush=True)
        write(dest/"files.json",files(dest))
    write(folder/"result.json",dict(product=product,recipe=recipe,missed=missing))
    if missing:raise SystemExit("Could not build "+", ".join(missing))


if __name__=="__main__":
    suite, = sys.argv[1:]
    if suite=="tools":prepare()
    else:build_group(suite)
