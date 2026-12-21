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


def crash_for(folder, executable, pid, uuid, since):
    name = executable.name
    for path in folder.glob(f"{name}-*.ips"):
        if path.is_symlink() or not path.is_file() or path.stat().st_mtime < since:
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
        if Path(report.get('procPath', '/')).resolve() != executable:
            continue
        images = report["usedImages"]
        assert images[0]["uuid"].lower() == uuid and images[0]["name"] == name
        index = report["faultingThread"]
        assert isinstance(index, int) and 0 <= index < len(report["threads"])
        frames = []
        for frame in report["threads"][index]["frames"]:
            image = images[frame["imageIndex"]]
            if image.get("uuid","").lower() != uuid and not image.get("path","").startswith(("/System/","/usr/lib/")):
                continue
            frames.append({
                "image": image.get("name"), "uuid": image.get("uuid"),
                "offset": frame["imageOffset"], "symbol": frame.get("symbol"),
            })
        return {"signal": report["exception"]["signal"], "frames": frames}


def exited(executable, bundle_id, run):
    log = out/(run+".log")
    rows = re.findall(rb"(?m)^"+re.escape(bundle_id.encode())+rb": (\d+)\r?$", log.read_bytes())
    start = json.loads((out/(run+".json")).read_bytes())["start"]
    records = {"exe":str(executable), "id":bundle_id}
    try:
        assert len(rows)==1, "No single app PID"
        pid = records["pid"] = int(rows[0])
        records["detached"] = live(pid, executable)
        deadline = time.monotonic()+90
        while live(pid, executable):
            if time.monotonic() >= deadline:
                raise TimeoutError("The probe is still running after simctl exited")
            time.sleep(.1)
        records["goneAt"] = time.time()
        return pid,start
    finally:
        write(out/(run+".exit.json"),records)


def any_fault(exe,pid,start):
    row, = read("dwarfdump","--uuid",str(exe)).splitlines()
    ident = str(uuid.UUID(row.split()[1]))
    folder = Path.home()/"Library/Logs/DiagnosticReports"
    until = time.monotonic()+8
    while True:
        match = crash_for(folder,exe,pid,ident,start)
        if match is not None or time.monotonic()>=until:
            return dict(uuid=ident,pid=pid,since=start,report=match)
        time.sleep(.25)


def read_direct(phone,bundle_id,exe,args,name,expected):
    help = sp.check_output([*sim,"help","launch"],stderr=sp.STDOUT,timeout=30)
    (out/(name+".help")).write_bytes(help)
    assert b"--stdout" in help and b"--stderr" in help
    data = Path(read(*sim,"get_app_container",phone,bundle_id,"data")).resolve(strict=True)
    assert phone.upper() in data.parts and "Devices" in data.parts
    files = {k:data/"Documents"/(uuid.uuid4().hex+".txt") for k in ["stdout","stderr"]}
    assert all(p.parent.resolve(strict=True)==p.parent and not os.path.lexists(p) for p in files.values())
    flags = ["--"+k+"="+str(p) for k,p in files.items()]
    take(name,"launch",*flags,phone,bundle_id,*args,exe=exe)
    pid,start = exited(exe,bundle_id,name)
    saved = []
    lines = []
    for stream,file in files.items():
        if os.path.lexists(file):
            assert file.resolve(strict=True)==file and file.is_file() and file.stat().st_size<65536
            output = file.read_bytes()
            (out/(name+"."+stream)).write_bytes(output)
            saved.append(stream)
            lines.extend(output.splitlines())
    printed = lines.count(expected.encode())==1
    facts = dict(expected=expected,streams=saved,printed=printed)
    if not printed:
        facts["faultCheck"]=any_fault(exe,pid,start)
    write(out/(name+".direct.json"),facts)


def launch_day(phone,bundle_id,exe,name,expected,*args):
    heard = take(name,"launch","--console",phone,bundle_id,*args,expected=expected,exe=exe)
    pid,start = exited(exe,bundle_id,name)
    if not heard:
        write(out/(name+".faults.json"),any_fault(exe,pid,start))
        try:
            read_direct(phone,bundle_id,exe,args,name+"-diagnostic",expected)
        except Exception:
            errors[name+"-diagnostic"]=traceback.format_exc()
            if still_working(exe): raise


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
        launch_day(phone,bundle_id,exe,arm+"-selection",(probes/arm/"tap.txt").read_text())
        seed = arm=="wrong-day"
        for lang in (["en"] if seed else core["CFBundleLocalizations"]):
            launch_day(phone,bundle_id,exe,arm+"-"+lang,
                       "Date field would resize" if seed else "First dates fit in "+lang,
                       "--first-fit","-AppleLanguages","("+lang+")","-AppleLocale",lang)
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
