"""Time the actual simctl commands, including ones that miss the repo deadline."""
import json
import os
import plistlib
import re
import subprocess as sp
import sys
import time
import traceback
import uuid
from pathlib import Path

from keep import contents, probes, releases, verify
from compare import out, version
from cold import devices, fresh_phone
from receipts import live, read, write

runtime = "com.apple.CoreSimulator.SimRuntime.iOS-" + version.replace(".", "-")
sim = ("xcrun","simctl")
errors = {}
late = []


def still_working(file):
    if file is None: return {}
    try:
        rows = sp.run(["/usr/bin/pgrep","-f",file.name],capture_output=True,timeout=10)
        found = {}
        for pid in map(int,rows.stdout.split()):
            if live(pid,file):
                facts = sp.check_output(["/bin/ps","-p",str(pid),"-o","etime,time,rss,state"],timeout=5)
                if live(pid,file): found[pid]=facts.decode().strip()
        return found
    except (OSError,sp.SubprocessError) as e:
        return {"error":str(e)}


def take(name, *args, exe=None, expected=None, ceiling=180):
    command = list(sim)+list(args)
    result = dict(command=command,start=time.time(),hostLoad=os.getloadavg(),expected=expected)
    start = time.monotonic()
    log = out/(name+".log")
    try:
        with log.open("xb") as f, sp.Popen(command,stdout=f,stderr=sp.STDOUT) as p:
            result["simctl"] = p.pid
            try:
                result["exit"]=p.wait(timeout=30)
            except sp.TimeoutExpired:
                late.append(name)
                result["after30"]=dict(app=still_working(exe),load=os.getloadavg(),seconds=time.monotonic()-start)
                try:
                    result["exit"]=p.wait(timeout=max(0,ceiling-(time.monotonic()-start)))
                except sp.TimeoutExpired:
                    result["atDeadline"]=still_working(exe)
                    p.kill()
                    result["killed"]=p.wait(timeout=30)
                    raise
        assert result["exit"]==0
        if expected:
            assert log.read_text().splitlines().count(expected)==1, expected
        return True
    except Exception:
        errors[name]=traceback.format_exc()
        return False
    finally:
        result.update(seconds=time.monotonic()-start,end=time.time(),ok=name not in errors)
        write(out/(name+".json"),result)


def calendar(phone, arm):
    bundle = probes/arm/"Calendar.app"
    core = plistlib.loads((bundle/"Info.plist").read_bytes())
    bundle_id = core["CFBundleIdentifier"]
    assert re.fullmatch(r"org\.exact\.calendar\.test-\d+",bundle_id)
    if not take(arm+"-install","install",phone,str(bundle)):return
    try:
        folder = Path(read(*sim,"get_app_container",phone,bundle_id,"app")).resolve(strict=True)
        assert phone.upper() in str(folder).upper()
        assert contents(bundle).items() <= contents(folder).items()
        exe = folder/"Calendar"
        take(arm+"-selection","launch","--console",phone,bundle_id,exe=exe,
             expected=(probes/arm/"tap.txt").read_text())
        seed = arm=="wrong-day"
        for lang in (["en"] if seed else core["CFBundleLocalizations"]):
            take(arm+"-"+lang,"launch","--console",phone,bundle_id,
                 "--first-fit","-AppleLanguages","("+lang+")","-AppleLocale",lang,exe=exe,
                 expected="Date field would resize" if seed else "First dates fit in "+lang)
        assert contents(bundle).items() <= contents(folder).items()
    finally:
        take(arm+"-remove","uninstall",phone,bundle_id)


if __name__=="__main__":
    suite, = sys.argv[1:]
    assert suite in ("days","buttons")
    verify()
    bits = json.loads((releases/"tested.json").read_bytes())
    assert bits["files"]==contents(probes)
    used={uuid.UUID(d["udid"]) for group in devices().values() for d in group}
    try:
        if suite=="days":
            with fresh_phone(out/"phone-for-days",runtime,used) as phone:
                for arm in ("calendar","wrong-day"):
                    try: calendar(phone,arm)
                    except Exception: errors[arm]=traceback.format_exc()
        else:
            for first,next in [("main","patch"),("patch","main")]:
                try:
                    with fresh_phone(out/("phone-first-"+first),runtime,used) as phone:
                        for i,build in enumerate([first,next,next,first]):
                            name="buttons-"+first+"-"+str(i)+"-"+build
                            app=probes/{"main":"Before","patch":"ButtonProbe"}[build]
                            take(name,"spawn",phone,str(app),exe=app,
                                 expected="BUTTON_METRICS_PASSED 18144",ceiling=360)
                            if "killed" in json.loads((out/(name+".json")).read_bytes()): break
                except Exception: errors[first]=traceback.format_exc()
    except Exception:
        errors["simulator"]=traceback.format_exc()
    finally:
        write(out/(suite+".json"),dict(errors=errors,over30=late))
        assert bits["files"]==contents(probes)
        verify()
    sys.exit(int(bool(errors)))
