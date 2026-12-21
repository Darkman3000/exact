import assert, { equal } from 'node:assert/strict';
import { randomBytes, createHash } from 'node:crypto';
import { once } from 'node:events';
import { open } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';

export const PART = 5_242_880;
export const origin = 'http://127.0.0.1:18743';
export const site = 'http://127.0.0.1:18744';

export async function inbox(films, out) {
  const events = [];
  const tickets = new Map();
  const errors = [];
  let next;
  const record = (action, fields = {}) => events.push({ action, at: performance.now(), ...fields });

  async function receive(req, res) {
    if (req.headers.origin) equal(req.headers.origin, site, 'request origin');
    res.setHeader('Access-Control-Allow-Origin', site);
    res.setHeader('Cache-Control', 'no-store');

    if (req.method === 'OPTIONS') {
      assert.ok(['PUT', 'GET'].includes(req.headers['access-control-request-method']));
      res.setHeader('Access-Control-Allow-Methods', 'GET, PUT');
      res.setHeader('Access-Control-Allow-Headers', 'Content-Type, Cache-Control, Pragma');
      record('preflight');
      res.writeHead(204).end();
      return;
    }

    function answer(status, text) {
      res.writeHead(status, {
        'Content-Type': 'text/plain; charset=utf-8',
        'Content-Length': Buffer.byteLength(text),
      }).end(text);
    }

    const address = new URL(req.url, origin);
    if (req.method === 'GET') {
      assert.ok(next, 'unexpected upload link');
      const shot = next;
      equal(address.pathname, '/link/' + shot.size + '/' + shot.part, 'requested part');
      const attempt = Number(address.searchParams.get('attempt'));
      assert.ok(Number.isSafeInteger(attempt) && attempt > 0);
      next = undefined;
      record('link', { ...shot.report, attempt });
      res.once('close', () => record('link-closed', { ...shot.report, answered: res.writableFinished }));
      await shot.beforeLink?.();
      const path = '/put/' + randomBytes(24).toString('hex');
      tickets.set(path, shot);
      return answer(200, origin + path);
    }

    equal(req.method, 'PUT');
    const shot = tickets.get(address.pathname);
    assert.ok(shot, 'missing or spent link');
    record('put', shot.report);
    tickets.delete(address.pathname);
    assert.notEqual(shot.status, 'none', 'host sent a refused part');
    const start = (shot.part - 1) * PART;
    const length = Math.min(PART, shot.size - start);
    assert.ok(length > 0);
    equal(req.headers['content-length'], String(length), 'Content-Length');

    const original = await open(join(films, shot.name), 'r');
    let saved;
    try {
      equal((await original.stat()).size, shot.size);
      if (shot.save) saved = await open(join(out, shot.name + '.part-' + shot.part), 'wx');
      const hash = createHash('sha256');
      let at = start;
      for await (const chunk of req.iterator({ destroyOnReturn: false })) {
        assert.ok(at + chunk.length <= start + length, 'sent too many bytes');
        const expected = Buffer.alloc(chunk.length);
        let offset = 0;
        while (offset < expected.length) {
          const { bytesRead } = await original.read(expected, offset, expected.length - offset, at + offset);
          assert.ok(bytesRead > 0, 'short fixture');
          offset += bytesRead;
        }
        assert.ok(expected.equals(chunk), 'wrong bytes starting at ' + at);
        hash.update(chunk);
        if (saved) await saved.writeFile(chunk);
        at += chunk.length;
      }
      equal(at - start, length);
      record('compared', { ...shot.report, start, length, sha256: hash.digest('hex') });
    } finally {
      await original.close();
      await saved?.close();
    }
    answer(shot.status, shot.status === 200 ? 'Every byte matched the clip.' : 'The link expired. Send this part again.');
  }

  function fail(error) {
    const message = error.message.replaceAll(/\/put\/[^\s'"]*/g, '/put/[spent]').replaceAll(/[a-f0-9]{48}/gi, '[redacted]');
    errors.push(new Error(message));
    record('failed', { message });
  }
  const server = createServer({ requestTimeout: 120000 }, (req, res) => {
    receive(req, res).catch(async error => {
      fail(error);
      try {
        for await (const _ of req) {} // finish the PUT so the sender can read the reply
      } catch {
        res.destroy();
        return;
      }
      res.writeHead(422, { Connection: 'close' }).end('The part did not match the clip.');
    });
  });
  server.on('clientError', (error, socket) => {
    fail(error);
    socket.destroy();
  });
  server.listen(18743, '127.0.0.1');
  await once(server, 'listening');

  function check() {
    if (errors.length) throw new AggregateError(errors, 'upload check failed');
  }
  return {
    events,
    check,
    expect(movie, part, { status = 200, save = false, beforeLink } = {}) {
      check();
      assert.ok(!next && [...tickets.values()].every(s => s.status === 'none'), 'unconsumed part');
      const { name, size } = movie;
      assert.ok(['Opening shot.mp4', 'Long take.mp4'].includes(name));
      assert.ok(Number.isSafeInteger(part) && part > 0 && (part - 1) * PART < size);
      assert.ok(!save || status === 200);
      const report = { name, size, part, status };
      record('expect', report);
      next = { ...report, report, save, beforeLink };
    },
    async finish() {
      server.closeIdleConnections();
      await new Promise((resolve, reject) => server.close(e => e ? reject(e) : resolve()));
      check();
      assert.ok(!next && [...tickets.values()].every(s => s.status === 'none'), 'missed an upload');
      const due = events.filter(e => e.action === 'expect' && e.status !== 'none');
      equal(events.filter(e => e.action === 'compared').length, due.length, 'each expected PUT');
    },
  };
}
