import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, copyFileSync, readdirSync, realpathSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { captureCommand, id, identify, save, sim, stamp, within } from './capture.mjs';
import { drive } from './speak.mjs';
import { meterFor } from './meter.mjs';
import { supply } from './timetable.mjs';

async function path(udid, group) {
  const p = realpathSync(await sim(['get_app_container', udid, id, group]));
  assert(p.includes('/' + udid + '/'));
  return p;
}
function pids(binary) {
  const lines = execFileSync('ps', ['-axww', '-o', 'pid=,comm='], { encoding: 'utf8' }).trim().split('\n');
  return lines.flatMap(l => {
    const m = /^\s*(\d+)\s+(\/\S.*)$/.exec(l);
    if (!m) return [];
    const [, pid, path] = m;
    if (!path.endsWith('/First Visit.app/First Visit')) return [];
    return realpathSync(path) === binary ? [Number(pid)] : [];
  });
}
const ns = () => process.hrtime.bigint();
async function after(anchor, ms) {
  const end = BigInt(anchor) + BigInt(ms) * 1_000_000n;
  while (ns() < end) await sleep(Math.max(1, Number(end - ns()) / 1e6));
}

export async function visit(udid, trial, dir, series, verify) {
  const { mode, count, days, kind, delay, ticket } = trial;
  const link = [days, kind, count].join('-');
  save(dir + '/trial.json', { ...trial, series, link });
  const log = e => appendFileSync(dir + '/steps.jsonl', JSON.stringify({ ...stamp(), ...e }) + '\n');
  const shot = async name => {
    log({ photo: name });
    await sim(['io', udid, 'screenshot', dir + '/' + name + '.png']);
    log({ photographed: name });
  };
  const data = await path(udid, 'data');
  const meter = meterFor(mode, data + '/tmp', dir);
  let agent, binary, film, finish, identity;
  const feed = await supply({ delay, series, mark: log });
  try {
    agent = drive(udid, dir, meter?.env ?? (mode === 'api' ? {} : undefined), log);
    const box = await agent.ask('layout ' + link, 12 * 60_000);
    assert(box.node, 'No station link');
    const tmp = await path(udid, 'data') + '/tmp';
    if (meter) assert.equal(tmp, data + '/tmp');
    binary = realpathSync(await path(udid, 'app') + '/First Visit');
    const running = pids(binary);
    assert.equal(running.length, 1);
    const [pid] = running;
    identity = await identify(pid, binary);
    log({ identity });
    verify('arrived', dir);
    await shot('station');
    if (trial.film) film = await captureCommand({ mode: 'film', pid, udid, dir, log });
    if (meter) finish = await meter.start(identity, { udid }, log);
    else await sleep(1200);
    assert.equal(feed.issued(), 0);
    const tap = async target => {
      const r = await agent.ask('tap ' + target);
      assert.equal(r.delivery, 'platform');
      assert.equal(r.touch?.type, 'direct');
    };
    await tap(link);
    const reply = await within(feed.first, 90_000, 'train times');
    assert.equal(reply.count, count);
    if (ticket) {
      await after(reply.end.mono, 16);
      await tap('buy');
    }
    await after(reply.end.mono, 4500);
    // Leave the scene alone until the last sample unless the visit asks for a ticket.
    const stop = finish;
    finish = null;
    await stop?.();
    await shot('arrived');
    const closeFilm = film;
    film = null;
    await closeFilm?.();
    log({ inspecting: 'board' });
    for (const target of ['code-' + count, JSON.stringify(series + ' 1'), JSON.stringify('Tickets: ' + Number(ticket))]) {
      assert((await agent.ask('layout ' + target)).node);
    }
    await tap('buy');
    assert((await agent.ask('layout ' + JSON.stringify('Tickets: ' + (1 + Number(ticket))))).node);
    await shot('bought');
    await tap('board-1');
    assert((await agent.ask('layout "On train 1"')).node);
    await shot('boarded');
    const nav = readdirSync(tmp).filter(f => f.startsWith('first-visit-' + pid + '-') && f.endsWith('.jsonl'));
    assert.equal(nav.length, 1);
    copyFileSync(tmp + '/' + nav[0], dir + '/nav.jsonl');
    assert.deepEqual(await identify(pid, binary), identity);
    verify('boarded', dir);
    save(dir + '/observed.json', { series, identity, replies: feed.log });
  } catch (e) {
    log({ failure: String(e) });
    await shot('stopped').catch(e => log({ noPhoto: String(e) }));
    throw e;
  } finally {
    try {
      await finish?.();
    } finally {
      try {
        await film?.();
      } finally {
        try {
          await agent?.close();
          if (binary) assert.deepEqual(pids(binary), []);
        } finally { await feed.close(); }
      }
    }
  }
}
