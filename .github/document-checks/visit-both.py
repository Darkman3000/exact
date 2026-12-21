"""Use stock Hello for every Shelf build on the same Mac."""
import json, subprocess as sp, sys, time
from pathlib import Path

kit=Path(__file__).resolve().parent

def dump(path,v):
    with path.open("x") as f:json.dump(v,f,indent=2)

def plan(arms):
    cases=[("hello","stock")]
    for arm in arms:
        modes=["sizes","files","main"] if arm!="common" else ["sizes","files"]
        cases.extend((mode,arm) for mode in modes)
    return [*cases,("hello","stock")]

passes=[
    ("laptop",(1024,768),plan(["stock","dock","both","settings"])),
    ("desktop",(1600,1200),plan(["settings","both","dock","stock","common"])),
    ("return",(1024,768),[("sizes","both"),("sizes","stock")]),
]

def screen(*args):
    raw=sp.check_output([kit/"screen",*map(str,args)],timeout=8)
    return json.loads(raw)

def ready(check):
    start=time.monotonic()
    since=previous=None
    while time.monotonic()-start<12:
        v=screen()
        if not check(v):
            since=None
        elif v!=previous or since is None:
            since=time.monotonic()
        elif time.monotonic()-since>=.4:
            return v
        previous=v
        time.sleep(.1)
    raise RuntimeError("display or app still changing: "+str(v))

def empty(v):return not any(v["apps"].values())

def visit(out,apps,archives,mode,arm):
    command=[sys.executable,"-I",kit/"open.py",mode,arm,"stock",archives,kit/"observe",out]
    with (out/"log").open("xb") as log:
        sp.run(command,cwd=apps,stdout=log,stderr=sp.STDOUT,timeout=200,check=True)

def compare(results,work,archives):
    errors={}
    original=ready(empty)
    dump(results/"initial.json",original)
    dump(results/"passes.json",passes)
    try:
        for name,points,cases in passes:
            p=results/name
            p.mkdir()
            def at_size(v):
                return empty(v) and v["scale"]==1 and v["screen"]==v["points"]==v["pixels"]==list(points)
            try:
                dump(p/"requested.json",screen("to",*points))
                settled=ready(at_size)
                dump(p/"screen.json",settled)
            except (RuntimeError,sp.SubprocessError) as exc:
                errors[name]=str(exc)
                continue
            for i,(mode,arm) in enumerate(cases):
                key=f"{i:02}-{mode}-{arm}"
                print(name,key,flush=True)
                out,apps=p/key,work/name/key
                out.mkdir()
                apps.mkdir(parents=True)
                dump(out/"before.json",settled)
                try:
                    visit(out,apps,archives,mode,arm)
                    if not (out/"finished.json").is_file():raise RuntimeError("missing visit")
                except (RuntimeError,sp.SubprocessError) as exc:
                    errors[name+"/"+key]=str(exc)
                settled=ready(at_size)
                dump(out/"after.json",settled)
    except BaseException as exc:
        errors["stopped"]=repr(exc)
        raise
    finally:
        dump(results/"errors.json",errors)
        dump(results/"restore.json",screen("restore",original["id"]))
        keys=("id","screen","points","pixels","scale","apps")
        dump(results/"restored.json",ready(lambda v:all(v[k]==original[k] for k in keys)))
    if errors:raise SystemExit("failed "+", ".join(errors))

if __name__=="__main__":
    compare(*[Path(p).resolve(strict=True) for p in sys.argv[1:]])
