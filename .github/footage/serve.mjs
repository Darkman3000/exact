import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [root, dist, source] = process.argv.slice(2);
const read = path => import(pathToFileURL(join(root, path)).href);
const { resolveApp } = await read('scripts/app.mjs');
const { builtAppMatches, jsTargetBuild, serveBuildTree, serveStatic } = await read('host/web/serve.mjs');
assert.ok(await builtAppMatches(dist, resolveApp(resolve(source))), 'need a full matching build');
const js = jsTargetBuild(dist);
const serve = js ? serveBuildTree : serveStatic;

const server = createServer(async (req, res) => {
  try { await serve(dist, req, res); }
  catch { process.exitCode = 1; res.destroy(); }
});

server.listen(18744, '127.0.0.1');
await once(server, 'listening');
console.log(js ? 'js' : 'wasm');
process.stdin.on('end', () => {
  server.close();
  server.closeIdleConnections();
});
process.stdin.resume();
