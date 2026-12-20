import assert from 'node:assert/strict';
import { appendFileSync, writeFileSync } from 'node:fs';

// Check XCTest before building and leave a ready runner for the first trial.
// The simulator's XCTest target is the touch runner itself.
export async function prepare(open, stop, silent, note) {
  for (let attempt = 1; attempt <= 3; attempt++) {
    note({ attempt });
    let touches;
    try {
      touches = await open();
    } catch (e) {
      const noLog = e.message === silent;
      note({ noLog });
      if (noLog && attempt < 3) continue;
      throw e;
    }
    try {
      note({ pid: touches.pid, kept: touches.kept, helloMs: touches.started });
    } finally {
      if (stop) await touches.end();
      await touches.close();
    }
    note({ closed: true, stop });
    return;
  }
}

if (import.meta.main) {
  const [udid, phase, dir] = process.argv.slice(2);
  assert(['stop', 'keep'].includes(phase));
  const out = dir + '/runner-' + phase + '.jsonl';
  writeFileSync(out, '', { flag: 'wx' });
  const { openTouches, runnerStartFailure } = await import(process.env.EXACT + '/host/apple/touches.mjs');
  const open = () => openTouches({ udid, appId: 'org.example.rowvisit' });
  try {
    await prepare(open, phase === 'stop', runnerStartFailure('timeout', false, ''), data =>
      appendFileSync(out, JSON.stringify({ at: Date.now(), ...data }) + '\n'));
  } catch (e) {
    // Keep the SDK call sites. XCTest output can contain its bridge token.
    const sites = [...String(e.stack).matchAll(/(touches|devices|cloak)\.mjs:\d+:\d+/g)];
    throw Error('XCTest could not connect or close. ' + sites.map(s => s[0]).join(', '));
  }
}
