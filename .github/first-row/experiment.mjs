import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdirSync } from 'node:fs';
import { visit } from './visit.mjs';
import { here, id, save, sim, stamp } from './capture.mjs';

export function plan() {
  const baseline = { count: 40, days: 'fortnight', kind: 'icons', delay: 400, ticket: false, film: false, mode: 'plain' };
  const film = { ...baseline, film: true };
  const display = { ...baseline, mode: 'display' };
  const stacks = { ...baseline, mode: 'stacks' };
  return [
    { ...baseline, count: 1, days: 'week' },
    { ...baseline, count: 5, mode: 'calibrate' },
    baseline, film, { ...baseline, mode: 'api' },
    display, stacks, { ...stacks, count: 5 },
    { ...stacks, kind: 'boxes' },
    stacks, display, baseline,
    { ...stacks, count: 80 },
    { ...film, ticket: true }, { ...stacks, ticket: true },
  ];
}

async function run(udid, out) {
  const trials = plan();
  save(out + '/plan.json', { trials, start: stamp(), udid, recipe: process.env.GITHUB_SHA });
  const verify = (verb, dir) => execFileSync('python3', ['-B', here + '/bundle.py', verb, out + '/product', id, udid, ...(dir ? [dir] : [])], { timeout: 300_000 });
  verify('install');
  const errors = {};
  const used = new Set();
  try {
    for (const [i, trial] of trials.entries()) {
      const dir = out + '/trial-' + i;
      mkdirSync(dir);
      let series;
      do { series = randomBytes(2).toString('hex').toUpperCase(); } while (used.has(series));
      used.add(series);
      console.log('Visit', i, JSON.stringify({ series, ...trial }));
      try { await visit(udid, trial, dir, series, verify); }
      catch (e) {
        errors[i] = e.stack ?? String(e);
        console.error(i, e);
        if (i === 0 || errors[i - 1]) break;
      }
    }
    save(out + '/errors.json', errors);
    assert.deepEqual(errors, {});
  } finally {
    try { verify('after'); } finally { await sim(['uninstall', udid, id]); }
  }
}
if (import.meta.main) await run(...process.argv.slice(2));
