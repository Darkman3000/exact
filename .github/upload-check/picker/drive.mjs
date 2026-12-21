import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { inbox } from './inbox.mjs';
import { onNative } from './on-native.mjs';
import { story } from './story.mjs';

const [host, mode, app, films, parts, out] = process.argv.slice(2);
const { open } = await import(pathToFileURL(resolve('scripts/agent.mjs')).href);
const movies = JSON.parse(await readFile(join(films, 'where-each-frame-goes.json')));
const box = await inbox(films, parts);
const storage = 'footage-' + randomUUID();
const screens = [], errors = [];
const clean = text => text.replace(/\/put\/[^\s"'\\]*/g, '/put/[cut]');
const note = (action, data) => {
  console.log(action, data?.n ?? '');
  screens.push({ action, at: performance.now(), ...data });
};

function failed(e) {
  process.exitCode = 1;
  errors.push(clean(String(e.stack ?? e)));
}

let s, child;
async function quit() {
  if (!s) return;
  await s.close();
  s = undefined;
  note('quit-the-app', { pid: child.pid, exit: child.exitCode, signal: child.signalCode });
}

async function launch() {
  await quit();
  s = await open({ host, storage, app, size: [448, 730], onProcess: p => { child = p; } });
  const executable = JSON.parse(execFileSync(process.env.COMPARE_PYTHON, [
    '-I', join(import.meta.dir, 'visit.py'), 'identify', String(child.pid),
  ], { encoding: 'utf8', timeout: 15000 }));
  note('opened-the-app', { pid: child.pid, executable });
  return onNative(s, box);
}

try {
  await story({ mode, launch, films, movies, box, note, out });
  note('finished');
} catch (e) {
  failed(e);
  if (s) {
    try {
      const { nodes } = await s.tree();
      note('last-screen', { nodes: nodes.filter(n => !n.inactive).map(({ type, props: p }) => [
        type, p.testId, p.text, p.value, p.checked, p.disabled,
      ]) });
    } catch (e) {
      failed(e);
    }
  }
} finally {
  await quit().catch(failed);
  await box.finish().catch(failed);
  const result = { host, mode, screens, server: box.events, errors };
  await writeFile(join(out, 'visit.json'), clean(JSON.stringify(result, null, 2)));
}
