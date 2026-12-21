import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { countAlarms, watchAlarms } from "./both-rang.mjs";
import { checkPage } from "./page.mjs";

// Keep the single Clock exactly as posted. Read its visible value.
function observe() {
  window.read=()=>{
    const text=id=>document.querySelector('[data-testid="'+id+'"]')?.innerText;
    const running=text("page");
    const num=s=>/^\d+$/.test(s)?Number(s):null;
    if(running!=null) return {
      page:running, a:num(text("A")), b:num(text("B")), tick:num(text("elapsed")?.split(" ")[2])
    };
    return {count:num(document.body?.innerText?.trim())};
  };
  window.changes=[];
  let last;
  new MutationObserver(()=>{
    const state=window.read();
    const key=JSON.stringify(state);
    if(key===last) return;
    window.changes.push({ms:performance.now(),...state});
    last=key;
  }).observe(document,{childList:true,characterData:true,subtree:true});
}

async function original(page, mark) {
  for(let count=0;count<=3;count++) {
    await page.waitForFunction(n=>window.changes.some(s=>s.count===n),count);
    await mark("tick-"+count);
  }
  const counts=await page.evaluate(()=>window.changes.filter(s=>s.count!=null).map(s=>s.count));
  assert(counts.length>=4);
  assert.deepEqual(counts,counts.map((_,i)=>i));
}

async function flipTheSwitch(page, mark) {
  const read=()=>page.evaluate(()=>window.read());
  const later=async (ticks,start=undefined)=>{
    const from=start??await read();
    await page.waitForFunction(n=>window.read().tick>=n, from.tick+ticks);
    return read();
  };
  const flip=()=>page.getByTestId("flip").click();
  await page.waitForFunction(()=>window.read().tick!=null);
  const start=await read();
  const off=await later(3,start);
  await mark("page-off",off);
  await flip();
  const on=await later(3);
  await mark("page-on",on);
  await flip();
  const settled=await later(1);
  const end=await later(3,settled);
  await mark("off-again",end);
  for(const s of [start,off,on,settled,end]) {
    assert.equal(s.page,s===on?"Page switch on":"Page switch off");
    for(const v of [s.a,s.b,s.tick]) assert(Number.isSafeInteger(v)&&v>=0);
    assert.equal(s.b%10,0);
  }
  assert(on.a>off.a);
  if(expected==="old") {
    assert.equal(off.a,0);
    assert.equal(off.b,0);
    assert(on.b>0);
    assert.equal(settled.a,end.a);
    assert.equal(settled.b,end.b);
  } else {
    for(const s of [start,off,on,settled,end]) assert.equal(s.b,0);
    assert(off.a>start.a);
    assert(end.a>settled.a);
  }
}

const root=process.env.GITHUB_WORKSPACE;
const temp=process.env.RUNNER_TEMP;
const out=join(temp,"results");
const {matched:expected}=JSON.parse(await readFile(join(out,"clock.json")));
assert(["old","new"].includes(expected));
const {chromium}=await import(pathToFileURL(join(root,"node_modules/playwright-core/index.mjs")));
const batch=join(out,"visits");
await mkdir(batch);
const home=await mkdtemp("/tmp/clock-");
const tmp=join(home,"tmp");
await mkdir(tmp,{mode:0o700});
process.env.TMPDIR=tmp;
const browser=await chromium.launch({
  headless:true,
  executablePath:process.env.CHROME_PATH,
  args:["--disable-gpu","--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"],
  env:{HOME:home,TMPDIR:tmp,PATH:"/usr/bin:/bin",LANG:"C.UTF-8"}
});
try {
  for(const [role,visit] of [["report",original],["app",flipTheSwitch]]) {
    await checkPage(browser,batch,role,async (page,mark,trace)=>{
      try { await visit(page,mark); }
      finally { trace.updates=await page.evaluate(()=>window.changes); }
    },{observe});
  }
  const published=join(out,"as-published");
  await mkdir(published);
  for(const role of ["alarms","inline"]) {
    await checkPage(browser,published,role,countAlarms(2,0,"Listening…"),{javaScriptEnabled:false});
    const shared=role==="alarms" && process.env.ARM!=="two";
    await checkPage(browser,batch,role,countAlarms(shared?4:2,shared?1:2,"Done"),{observe:watchAlarms});
  }
} finally {
  await browser.close();
}
