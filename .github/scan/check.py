"""Compile the public SDK with the same flags as an app that uses a local module."""
import hashlib, json, os, shutil, subprocess, traceback
from pathlib import Path

kit = Path(__file__).resolve().parent
temp = Path(os.environ["RUNNER_TEMP"])
product = temp/"sdk-work"
report = temp/"receipts"

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def read(*args):
    return subprocess.check_output(args).decode().strip()

def invoke(folder,label,args):
    print(folder.name,label,flush=True)
    with (folder/(label+".log")).open("xb") as log:
        result = subprocess.run(args,cwd=product,timeout=240 if label!="cancel" else 60,
                                stdout=log,stderr=subprocess.STDOUT)
    (folder/(label+".json")).write_text(json.dumps(dict(argv=args,exit=result.returncode)))
    return result.returncode

def sources(pin):
    for file in ("ExactModules.swift","ExactAppModules.swift","ExactSDK.swift"):
        data = subprocess.check_output(["git","show",pin+":modules/apple-runtime/"+file])
        (product/file).write_bytes(data)

def build(version,sdk,target,name,pin):
    assert pin in (os.environ["BASE"],os.environ["FIX"]) and name in ("main","fix","cancel-the-current-scan")
    folder = report/sdk/name
    folder.mkdir(parents=True)
    product.mkdir()
    try:
        sources(pin)
        negative = name=="cancel-the-current-scan"
        if negative:
            # Would the check notice if an old handler cancelled the *current* slot?
            file = product/"ExactSDK.swift"
            src = file.read_text()
            needle = "[weak self, weak slot] in self?.cancel(key, slot)"
            assert src.count(needle)==1
            file.write_text(src.replace(needle,"[weak self] in self?.cancel(key, self?.slots[key])"))

        compiler = ["xcrun","swiftc","-parse-as-library","-Osize","-whole-module-optimization",
                    "-swift-version","6","-sdk",read("xcrun","--sdk",sdk,"--show-sdk-path"),
                    "-I",str(product),"-module-cache-path",str(temp/("cache-"+sdk))]
        for args in [["ExactModules.swift"],["ExactAppModules.swift","ExactSDK.swift"]]:
            mod = Path(args[0]).stem
            rc = invoke(folder,mod,compiler+["-target",target,"-module-name",mod,
                "-emit-library","-static","-emit-module","-emit-module-path",mod+".swiftmodule",
                "-enable-library-evolution","-emit-module-interface-path",mod+".swiftinterface",
                *args,"-o","lib"+mod+".a"])
            if rc:
                assert name=="main" and mod=="ExactAppModules"
                lines = (folder/(mod+".log")).read_text().splitlines()
                errors = [s for s in lines if "error:" in s and "|" not in s and "failed" not in s]
                assert all("risks causing data races" in s for s in errors)
                for var in ("slot","self"):
                    assert any(f"sending '{var}'" in s for s in errors)
                return "Swift refused both weak captures"

        if sdk=="macosx":
            rc = invoke(folder,"link",compiler+["-target","arm64-apple-macos26.0",
                        "-L",str(product),"-lExactAppModules","-lExactModules",
                        str(kit/"Scanner.swift"),"-o","scanner"])
            assert rc==0
            rc = invoke(folder,"cancel",["./scanner"])
            want = ("FAIL · The first cancellation stopped the next scan" if negative else
                    "PASS · 128 off-thread cancellations and 128 late cancellations")
            assert rc==int(negative) and (folder/"cancel.log").read_text().strip()==want
            return want
        return "Built the iOS SDK"
    finally:
        (folder/"what-ran.json").write_text(json.dumps(dict(
            source=read("git","show","-s","--format=%H %T",pin),negative=name=="cancel-the-current-scan",
            files={str(p.relative_to(product)):dict(bytes=p.stat().st_size,sha=sha(p))
                   for p in sorted(product.rglob("*")) if p.is_file()})))
        shutil.rmtree(product)

def main():
    base,fix,recipe = (os.environ[k] for k in ("BASE","FIX","GITHUB_SHA"))
    assert read("git","diff","--name-only",base,fix)=="modules/apple-runtime/ExactSDK.swift"
    assert read("git","show","-s","--format=%P",fix)==base
    version = read("xcodebuild","-version")
    assert version.splitlines()[0]=="Xcode "+os.environ["VERSION"]
    (report/"pins.json").write_text(json.dumps(dict(
        xcode=version,swift=read("xcrun","swiftc","--version"),mac=read("sw_vers"),
        recipe=read("git","show","-s","--format=%H %T",recipe),
        kit={p.name:sha(p) for p in kit.iterdir() if p.is_file()})))
    outcomes,errors = {},[]
    for sdk,target in [("macosx","arm64-apple-macos14.0"),
                       ("iphonesimulator","arm64-apple-ios17.0-simulator")]:
        outcomes[sdk] = {}
        cases = [("main",base),("fix",fix)]
        if sdk=="macosx":
            cases.append(("cancel-the-current-scan",fix))
        for name,pin in cases:
            try:
                note = build(version,sdk,target,name,pin)
            except Exception:
                errors.append([sdk,name])
                note = traceback.format_exc()
            print(note,flush=True)
            outcomes[sdk][name] = note
            (report/"results.json").write_text(json.dumps(outcomes,indent=2))
    assert not errors,errors

if __name__=="__main__":
    main()
