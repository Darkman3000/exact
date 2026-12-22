import { expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { realAdmission, runtimeSource } from '../web/tests/stand-ins.mjs';

// The JS target's count of held fetches (LLP 1016.000 D9), ts-fetch.js and held.js as they are, over a stand-in
// `fetchWith` whose replies the test lets through: on the page an answer counts for no clock only while every piece of
// work it has out is a held fetch, and counts again for what follows the held reply. In a render an answer's ticket
// counts nothing in `inflight`: `answersAtWork` and `unfinishedIO` report its work, which is what the render waits for.

test.each([['on the page', false], ['in a render', true]])('an answer is held only while its held fetch is all it awaits, and counts again for the work after it, %s', async (_where, rendering) => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-held-count-'));
  for (const name of ['ts-fetch.js', 'held.js']) writeFileSync(resolve(dir, name), runtimeSource(name));
  writeFileSync(resolve(dir, 'admission.js'), `${realAdmission}
export class FetchError extends Error {} export const overlaying = { on: false }; export const inOverlay = what => new Error(what);
export const fetchWith = (grants, input) => globalThis.heldGates(String(input));\n`);
  writeFileSync(resolve(dir, 'admission-data.js'), 'export const tsGrantSet = {};\n');
  const gates = new Map();
  const hadRender = Object.hasOwn(globalThis, '__exactRender'), render = globalThis.__exactRender;
  globalThis.__exactRender = rendering;
  globalThis.heldGates = input => new Promise(ok => gates.set(input, () => ok(new Response('x'))));
  try {
    const tsf = await import(pathToFileURL(resolve(dir, 'ts-fetch.js')).href);
    expect(tsf.unfinishedIO()).toBe(false);
    const held = await import(pathToFileURL(resolve(dir, 'held.js')).href);
    Object.assign(tsf.answering, { loose: held.looseFetch, heldReply: held.heldReply });
    const inflight = { n: 0 }, owner = {}, call = {}, t = { id: 1, name: 'item', owner, call, waiting: true, promise: new Promise(() => {}) };
    owner.ticket = t;
    held.counted(t, inflight);
    held.trackAnswer(t);
    expect(inflight.n).toBe(rendering ? 0 : 1);
    // In the answer's turn: a held fetch and an ordinary piece of work beside it.
    tsf.answering.call = call;
    const poll = tsf.fetch('https://x.test/changes', { exactHeld: true });
    expect(tsf.unfinishedIO()).toBe(rendering);
    let finish;
    const work = tsf.ordinary(() => new Promise(ok => { finish = ok; }));
    const digest = tsf.crypto.subtle.digest('SHA-256', new Uint8Array(1));
    tsf.answering.call = null;
    expect(inflight.n).toBe(rendering ? 0 : 1);
    expect(held.heldAsks()).toEqual([]);
    expect(held.answersAtWork()).toBe(true);
    await digest;
    finish();
    await work;
    // Only the held fetch out: no clock waits on the answer, and it is named.
    expect(inflight.n).toBe(0);
    expect(held.heldAsks()).toEqual([{ name: 'item', ticket: 1 }]);
    // A fetch tied to no answer (a plain `.then`): held candidates count again while it is out.
    const loose = tsf.fetch('https://x.test/other');
    expect(inflight.n).toBe(rendering ? 0 : 1);
    gates.get('https://x.test/other')();
    await loose;
    expect(inflight.n).toBe(0);
    expect(held.answersAtWork()).toBe(true); // the held fetch, which a render waits for
    // The held reply lands: one reply counted, and the answer's work after it counts again.
    gates.get('https://x.test/changes')();
    await poll;
    expect(tsf.unfinishedIO()).toBe(false);
    expect(held.heldReplies()).toEqual({ item: 1 });
    expect(inflight.n).toBe(rendering ? 0 : 1);
    expect(held.answersAtWork()).toBe(false); // nothing of its own out: a render does not wait for it
    expect(held.heldAsks()).toEqual([]);
    // Superseded while held: unnamed, and its late reply is no reply.
    tsf.answering.call = call;
    const again = tsf.fetch('https://x.test/changes2', { exactHeld: true });
    tsf.answering.call = null;
    owner.ticket = { id: 2 };
    call.settled = true;
    expect(held.heldAsks()).toEqual([]);
    expect(tsf.unfinishedIO()).toBe(rendering);
    gates.get('https://x.test/changes2')();
    await again;
    expect(tsf.unfinishedIO()).toBe(false);
    expect(held.heldReplies()).toEqual({ item: 1 });
    tsf.answering.call = {};
    const detached = tsf.fetch('https://x.test/detached', { exactHeld: true });
    tsf.answering.call.settled = true;
    tsf.answering.call = null;
    expect(tsf.unfinishedIO()).toBe(rendering);
    gates.get('https://x.test/detached')();
    await detached;
    expect(tsf.unfinishedIO()).toBe(false);
    expect(held.heldReplies()).toEqual({ item: 1 });
    const failure = new Error('I/O failed');
    const rejected = tsf.ordinary(() => Promise.reject(failure));
    expect(tsf.unfinishedIO()).toBe(rendering);
    await expect(rejected).rejects.toBe(failure);
    expect(tsf.unfinishedIO()).toBe(false);
    expect(() => tsf.ordinary(() => { throw failure; })).toThrow(failure);
    expect(tsf.unfinishedIO()).toBe(false);
    // A parallel mutation's ticket lives in `owner.tickets`, not `owner.ticket`.
    const parallel = { parallel: true, ticket: null, tickets: [] };
    const pCall = {}, pt = { id: 9, name: 'upload', owner: parallel, call: pCall, waiting: true, promise: new Promise(() => {}) };
    parallel.tickets.push(pt);
    held.counted(pt, inflight);
    held.trackAnswer(pt);
    tsf.answering.call = pCall;
    const pPoll = tsf.fetch('https://x.test/parallel', { exactHeld: true });
    tsf.answering.call = null;
    expect(held.heldAsks()).toEqual([{ name: 'upload', ticket: 9 }]);
    expect(held.heldTickets()).toEqual([pt]);
    expect(held.answersAtWork()).toBe(true);
    gates.get('https://x.test/parallel')();
    await pPoll;
    expect(held.heldReplies()).toEqual({ item: 1, upload: 1 });
    expect(held.heldAsks()).toEqual([]);
    expect(held.answersAtWork()).toBe(false);
    parallel.tickets = [];
  } finally {
    if (hadRender) globalThis.__exactRender = render; else delete globalThis.__exactRender;
    delete globalThis.heldGates;
    rmSync(dir, { recursive: true, force: true });
  }
});
