"""Try the original clock, then check which state schedules each tick."""
from hashlib import sha256
from pathlib import Path
import json,os,shutil,subprocess as sp,sys,time,traceback

HERE=Path(__file__).resolve().parent
ARM=sys.argv[1]
PINS=json.loads((HERE/"revisions.json").read_bytes())
ROOT=Path(os.environ["GITHUB_WORKSPACE"]).resolve(strict=True)
TEMP=Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
OUT=TEMP/"results"
os.chdir(ROOT)

def report(path,value):
    with path.open("x") as f:print(json.dumps(value,indent=2),file=f)

def exact_tree():
    current=sp.check_output(["git","log","-1","--format=%H %T"],text=True).split()
    assert current==PINS[ARM] and not sp.check_output(["git","status","--porcelain"])

def run(test,args,*,cwd=ROOT,expected=0):
    exact_tree()
    print(test, *args, flush=True)
    folder=OUT/test;folder.mkdir()
    start=time.monotonic()
    result=None
    try:
        with (folder/"output").open("xb") as out,(folder/"errors").open("xb") as err:
            result=sp.run(args,cwd=cwd,stdout=out,stderr=err,timeout=5400).returncode
    finally:
        report(folder/"status.json",dict(args=list(map(str,args)),exit=result,seconds=time.monotonic()-start, cwd=str(cwd),
            files={p:sha256((folder/p).read_bytes()).hexdigest() for p in ('errors','output')}))
    exact_tree()
    assert result in (expected if isinstance(expected,tuple) else (expected,)), (test,result)
    return folder/"output",result

def without_checkpoints(r):
    return dict(verdict=r["verdict"],exit_code=r["exit_code"],tests=[
        {k:v for k,v in test.items() if k!="checkpoint"} for test in r["result"]["tests"]])


def main():
    exact_tree()
    report(OUT/"product.json",dict(commit=PINS[ARM][0],tree=PINS[ARM][1],
        recipe=os.environ["GITHUB_SHA"],free_bytes=shutil.disk_usage(ROOT).free))
    shutil.copytree(HERE/"app",OUT/"inputs")
    target=ROOT/"target"
    assert not target.exists()
    os.environ["CARGO_TARGET_DIR"]=str(target)
    run("javascript",["bun","install","--frozen-lockfile"])
    run("rust",["cargo","fetch","--locked"])
    log,_=run("tools",["cargo","build","--locked","--offline","--message-format=json-render-diagnostics",
                         "-p","exact-cli","--bin","exact"])
    out=[json.loads(s) for s in log.read_text().splitlines()]
    units=[r for r in out if r["reason"]=="compiler-artifact"]
    assert out[-1]=={"reason":"build-finished","success":True} and units and not any(r["fresh"] for r in units)
    (cli,)= [Path(r["executable"]) for r in units if r.get("executable") and r["target"]["name"]=="exact"]
    assert cli==target/"debug/exact" and target in cli.resolve().parents
    report(OUT/"compiler.json",dict(sha256=sha256(cli.read_bytes()).hexdigest(),units=len(units)))

    def original():
        app=HERE/"report"
        shutil.copytree(app, OUT/"report")
        log,_=run("report-check",[cli,"check","app.contract","--json"],cwd=app)
        result=json.loads(log.read_bytes())
        assert (result["verb"],result["verdict"],result["result"]["file"])==("check","pass","app.contract")

    def alarms():
        inline=HERE/"inline"
        shutil.copytree(HERE/"alarms",inline)
        code=(inline/"app.contract").read_text()
        column="\n    column gap=8:"
        box='\n    box display="flex" flex-direction="column" gap=8:'
        assert code.count(column)==1
        (inline/"app.contract").write_text(code.replace(column,box))

        observed=json.loads((HERE/"heard.json").read_bytes())
        for role in ("alarms","inline"):
            app=HERE/role
            shutil.copytree(app, OUT/("input-"+role))
            log,status=run(role+"-test",[cli,"test","--json"],cwd=app,expected=(0,1))
            result=json.loads(log.read_bytes())
            actual=without_checkpoints(result)
            two=role=="inline" or ARM=="two"
            assert status==result["exit_code"] and actual==observed["inline" if two else "alarms"],result

    def browser():
        sites=OUT/"sites";sites.mkdir()
        for role in ("report","app","alarms","inline"):
            log,_=run(role+"-web",[cli,"build","web","--out",sites/role,"--json"],cwd=HERE/role)
            assert json.loads(log.read_bytes())["verdict"]=="pass"
        run("chrome",["node",HERE/"visit.mjs"])

    def samples():
        checked,_=run("ios-check",[cli,"check","ios","--json"],cwd=HERE/"app")
        assert json.loads(checked.read_bytes())["verdict"]=="pass"
        cases=json.loads((HERE/"observed.json").read_bytes())
        log,status=run("three-clocks",[cli,"test","--json"],cwd=HERE/"app",expected=(0,1))
        r=json.loads(log.read_bytes())
        actual=without_checkpoints(r)
        assert status==r["exit_code"]
        expected={"current":["old"],"scoped":["new"],"two":["new"]}[ARM]
        match,=[k for k in expected if actual==cases[k]]
        report(OUT/"clock.json",dict(matched=match,result=actual))

    def regressions(target,selection,required):
        import re
        log,_=run(target,["cargo","test","--locked","--offline","-p","contract","--test",target,"--",
                          "--test-threads=1",*selection])
        passed=re.findall(r"^test ([\w:]+) \.\.\. ok$",log.read_text(),re.M)
        assert len(passed)==len(set(passed)) and "test result: ok." in log.read_text()
        for name in required:
            assert any(p.endswith("::"+name) for p in passed),name
        return passed

    tests=[
        ("original",original),
        ("who-ticks",samples),
        ("one-ring-per-copy",alarms),
        ("screen",browser),
        ("lifetime",lambda:regressions("it",["child_state_lifetime::","migrate::","stack_depth::"],[
            "migration_distinguishes_a_conditional_mutation_from_a_misplaced_task",
            "a_childs_task_reads_the_gate_key_delay_and_live_props_of_its_use",
        ])),
        ("shared",lambda:regressions("compiled_components",[],[
            "shared_def_timers_fire_per_instance_as_inline_does",
            "shared_def_timers_keep_each_instance_on_its_own_clock",
        ])),
        ("breakpoints",lambda:regressions("vnext",["llp1223_001::"],[
            "width_media_omits_unreachable_rows",
        ])),
    ]
    ok={}
    errors={}
    for name,check in tests:
        try: ok[name]=check() or "passed"
        except Exception: errors[name]=traceback.format_exc()
    exact_tree()
    assert json.loads((OUT/"compiler.json").read_bytes())["sha256"]==sha256(cli.read_bytes()).hexdigest()
    report(OUT/"verdicts.json",dict(ok=ok,errors=errors))
    if errors:raise SystemExit("\n".join(errors.values()))

if __name__=="__main__":main()
