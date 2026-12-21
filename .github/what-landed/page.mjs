import assert from "node:assert/strict";
import { createServer } from "node:http";
import { join, extname, resolve } from "node:path";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const mime = {".html":"text/html; charset=utf-8",".js":"text/javascript",".mjs":"text/javascript",".css":"text/css",
  ".json":"application/json",".wasm":"application/wasm",".png":"image/png",".svg":"image/svg+xml"};

export async function checkPage(browser, batch, role, use, {observe, viewport, javaScriptEnabled=true}={}) {
  const receipt = {browser: browser.version(), role, files:{}, requests:[], steps:[], errors:[]};
  const files = new Map();
  async function load(dir, prefix="") {
    for (const entry of await readdir(dir,{withFileTypes:true})) {
      const key = prefix+"/"+entry.name;
      const full = join(dir,entry.name);
      if (entry.isDirectory()) await load(full,key);
      else {
        assert(entry.isFile());
        const bytes = await readFile(full);
        files.set(key,bytes);
        receipt.files[key]=sha(bytes);
      }
    }
  }
  await load(resolve(batch,"..","sites",role));
  const server = createServer((request,response) => {
    const path = new URL(request.url, "http://127.0.0.1").pathname;
    let key = path;
    if (!files.has(key)) key += (key.endsWith("/")?"":"/")+"index.html";
    const bytes=files.get(key);
    const code=bytes?200:404;
    receipt.requests.push({path,key,code});
    response.writeHead(code,{"Content-Type":mime[extname(key)] || "application/octet-stream"});
    response.end(bytes);
  });

  const dest=resolve(batch,role);
  await mkdir(dest);
  const opts={javaScriptEnabled,locale:"en-US",viewport:viewport??{width:390,height:640},serviceWorkers:"block"};
  receipt.context=opts;
  const context=await browser.newContext(opts);
  const page=await context.newPage();
  try {
    await new Promise((ok,no)=>server.once("error",no).listen(0,"127.0.0.1",ok));
    const origin="http://127.0.0.1:"+server.address().port;
    await context.route("**/*",route=>{
      const url=route.request().url();
      if(new URL(url).origin===origin) return route.continue();
      receipt.errors.push("outside request: "+url);
      return route.abort();
    });
    page.on("pageerror",err=>receipt.errors.push(err.message));
    if(observe) await page.addInitScript(observe);
    const main=await page.goto(origin+"/");
    assert.equal(sha(await main.body()),receipt.files["/index.html"]);
    await use(page, async (name, result)=>{
      const image=join(dest,name+".png");
      const before=await page.locator("body").innerText();
      await page.screenshot({path:image});
      const after=await page.locator("body").innerText();
      receipt.steps.push({name,result,before,after,image:sha(await readFile(image)),wall:Date.now()});
    },receipt);
    assert.deepEqual(receipt.errors,[]);
    receipt.passed=true;
  } catch(err) {
    receipt.failure=err.stack;
    receipt.last=await page.locator("body").innerText().catch(()=>null);
    throw err;
  } finally {
    await context.close();
    if(server.listening) await new Promise(ok=>server.close(ok));
    await writeFile(join(dest,"result.json"),JSON.stringify(receipt,null,2),{flag:"wx"});
  }
}
