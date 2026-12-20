import { expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { engineTests } from '../../scripts/coverage.mjs';

const { chromium: test, webkit } = await engineTests(['chromium', 'webkit']);

// `fn(arg)` in a page of `engine`'s browser that serves this directory's modules.
async function inPage(fn, arg, engine) {
  const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(request) {
    const path = new URL(request.url).pathname;
    if (path.endsWith('.js')) return new Response(readFileSync(resolve(import.meta.dirname, path.slice(1))),
      { headers: { 'content-type': 'text/javascript' } });
    return new Response('<!doctype html>');
  } });
  const browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${server.port}`);
    return await page.evaluate(fn, arg);
  } finally { await browser.close(); server.stop(true); }
}

for (const backing of ['Blob', 'File', 'ArrayBuffer']) {
  for (const empty of [false, true]) {
    test(`${empty ? 'an empty append preserves' : 'an append extends'} a ${backing}-backed app file`, async () => {
      const result = await inPage(async ({ backing, empty }) => {
        const { createFileStore } = await import('/storage-fs.js');
        const store = createFileStore('append');
        const original = new Uint8Array([0, 128, 255, 65]);
        const source = 'app:/tmp/source', path = 'app:/data/kept', copy = 'app:/data/copy';
        try {
          if (backing === 'ArrayBuffer') await store.writeFile(source, original);
          else await store.putBlob(source, backing === 'File'
            ? new File([original], 'picked.mp3', { type: 'audio/mpeg' })
            : new Blob([original], { type: 'audio/mpeg' }));
          await store.rename(source, path);
          await store.copyFile(path, copy);
          // A view's surrounding bytes do not belong to the append, nor do later caller edits.
          const data = new Uint8Array([99, 66, 0, 254, 99]);
          const append = store.appendFile(path, empty ? data.subarray(1, 1) : data.subarray(1, 4));
          data.fill(88);
          await append;
          const typeAfterAppend = (await store.blob(path, 'application/octet-stream')).blob.type;
          await store.appendFile(path, new Uint8Array());
          const { blob } = await store.blob(path, 'application/octet-stream');
          // A copy keeps a picked file's type: one asked for with none shows the stored type itself.
          const copyType = (await store.blob(copy, '')).blob.type;
          return {
            bytes: Array.from(new Uint8Array(await store.readFile(path))),
            size: (await store.stat(path)).size,
            copy: Array.from(new Uint8Array(await store.readFile(copy))),
            blob: Array.from(new Uint8Array(await blob.arrayBuffer())),
            typeAfterAppend,
            typeAfterEmptyAppend: blob.type,
            copyType,
          };
        } finally { store.close(); }
      }, { backing, empty });
      const bytes = empty ? [0, 128, 255, 65] : [0, 128, 255, 65, 66, 0, 254];
      const type = backing === 'ArrayBuffer' ? 'application/octet-stream' : 'audio/mpeg';
      expect(result).toEqual({ bytes, size: bytes.length, copy: [0, 128, 255, 65], blob: bytes,
        typeAfterAppend: type, typeAfterEmptyAppend: type, copyType: backing === 'ArrayBuffer' ? '' : 'audio/mpeg' });
    }, 60_000);
  }
}

test('after an interrupted open, upgrade or unexpected close, file bodies keep their types and size limits', async () => {
  const result = await inPage(async () => {
    const { createFileStore } = await import('/storage-fs.js');
    const store = createFileStore('body-bound');
    const bytes = new Uint8Array(9).fill(7);
    const written = 'app:/data/written', reply = 'app:/data/fetched', picked = 'app:/tmp/picked.mp4';
    try {
      indexedDB.open = () => { delete indexedDB.open; throw new DOMException('Interrupted', 'AbortError'); };
      const failed = await store.stat('app:/data').catch(error => error.kind);
      await store.writeFile(written, bytes);
      await store.putBlob(reply, new Blob([bytes]));
      await store.putBlob(picked, new File([bytes], 'clip.mp4', { type: 'video/mp4' }));
      const upgrade = await new Promise((resolve, reject) => {
        const request = indexedDB.open('exact-storage:body-bound', 2);
        request.onupgradeneeded = () => request.transaction.abort();
        request.onerror = () => resolve(request.error.name);
        request.onblocked = request.onsuccess = () => reject(new Error('expected an aborted upgrade'));
      });
      let db;
      indexedDB.open = (...args) => {
        delete indexedDB.open;
        const request = indexedDB.open(...args);
        request.addEventListener('success', () => { db = request.result; });
        return request;
      };
      // Only the app-written file counts against the request body limit (eight bytes here).
      const types = await Promise.all([written, reply, picked].map(async path => (await store.blob(path, 'application/pdf')).blob.type));
      db.close();
      db.dispatchEvent(new Event('close')); // Only the browser's forced close delivers this event.
      const limit = await store.blob(written, '', 8, 'exactBodyFrom', true).catch(e => e.code);
      const size = (await store.blob(picked, '', 8, 'exactBodyFrom', true)).blob.size;
      const image = await store.blob(picked, '', 8).catch(e => e.code);
      IDBObjectStore.prototype.get = IDBObjectStore.prototype.getKey = () => { throw new Error('realpath read the whole file'); };
      return { failed, upgrade, types, limit, size, image, path: await store.realpath('app:/data//written') };
    } finally { store.close(); }
  });
  expect(result).toEqual({ failed: 'Unavailable', upgrade: 'AbortError', types: ['application/pdf', 'application/pdf', 'video/mp4'],
    limit: 'too-large', size: 9, image: 'too-large', path: 'app:/data/written' });
}, 60_000);

test('a rename onto the other kind of entry is EISDIR or ENOTDIR, as rename(2) answers natively', async () => {
  const codes = await inPage(async () => {
    const { createFileStore } = await import('/storage-fs.js');
    const store = createFileStore('rename-kinds');
    const code = (promise) => promise.then(() => 'renamed', (error) => error.code);
    try {
      await store.mkdir('app:/data/folder');
      await store.writeFile('app:/data/file', new Uint8Array([1]));
      return [await code(store.rename('app:/data/file', 'app:/data/folder')),
        await code(store.rename('app:/data/folder', 'app:/data/file'))];
    } finally { store.close(); }
  });
  expect(codes).toEqual(['EISDIR', 'ENOTDIR']);
}, 60_000);

test('known-folder paths refuse with NotSupportedError before browser app storage', async () => {
  const result = await inPage(async () => {
    const { normalizePath } = await import('/storage-fs.js');
    return ['desktop', 'documents', 'downloads', 'music', 'pictures', 'videos', 'screenshots'].map(name => {
      try { normalizePath(`${name}:/shot.png`); return 'allowed'; }
      catch (error) { return [error.name, error.code, error.message]; }
    });
  });
  expect(result).toEqual(Array(7).fill(['NotSupportedError', 'failed', 'NotSupportedError: well-known folders are unavailable on this host']));
});

for (const name of ['DataCloneError', 'NotSupportedError', 'UnknownError']) test(`putBlob preserves bytes and MIME type after ${name}`, async () => {
  const result = await inPage(async name => {
    const { createFileStore } = await import('/storage-fs.js');
    const originalPut = IDBObjectStore.prototype.put;
    let refusal = new DOMException('Blob unavailable', name);
    IDBObjectStore.prototype.put = function (value, ...rest) {
      if (refusal && value?.contents instanceof Blob) throw refusal;
      return originalPut.call(this, value, ...rest);
    };
    const store = createFileStore('webkit-private-fallback');
    try {
      const payload = new Uint8Array([1, 2, 3, 4]);
      const nine = new Uint8Array([0, 1, 2, 3, 4, 5, 6, 7, 8]);
      await store.putBlob('app:/cache/typed.png', new File([payload], 'a.png', { type: 'image/png' }));
      await store.putBlob('app:/cache/untyped.png', new Blob([payload]));
      await store.putBlob('app:/cache/picked-large.bin', new File([nine], 'big.bin', { type: 'application/octet-stream' }));
      await store.writeFile('app:/cache/written-large.bin', nine);
      await store.copyFile('app:/cache/typed.png', 'app:/cache/copied.png');
      const path = 'app:/cache/copied-large.bin', part = 'app:/cache/part';
      await store.copyFile('app:/cache/picked-large.bin', path);
      await store.appendFile('app:/cache/typed.png', new Uint8Array([5]));
      await store.appendFile('app:/cache/picked-large.bin', new Uint8Array([8]));
      const typed = await store.blob('app:/cache/typed.png', 'application/octet-stream');
      const untyped = await store.blob('app:/cache/untyped.png', 'image/webp');
      const copied = await store.blob('app:/cache/copied.png', '');
      const body = async file => (await store.blob(file, '', 8, 'exactBodyFrom', true)).blob;
      await store.writeFile(part, await store.readRange(path, 3, 3, { expect: await store.stat(path) }));
      const refused = await store.putBlob('app:/cache/refused.png', new Blob([payload]), () => new Error('stopped')).then(() => 'ok', e => e.message);
      // A temporary refusal must not force the next video through a byte record.
      refusal = null;
      const video = new File([nine], 'clip.mp4');
      video.arrayBuffer = () => { throw new Error('read the whole video'); };
      await store.putBlob('app:/cache/clip.mp4', video);
      const failures = [];
      for (const name of ['QuotaExceededError', 'AbortError']) {
        refusal = new DOMException(name, name);
        failures.push(await store.putBlob('app:/cache/clip.mp4', new Blob([payload])).then(() => 'ok', e => e.message));
      }
      refusal = null;
      await store.putBlob('app:/cache/retry.mp4', video);
      const saved = await store.blob('app:/cache/clip.mp4', '');
      return {
        failures,
        videoBytes: saved.blob.size,
        typedBytes: Array.from(new Uint8Array(await typed.blob.arrayBuffer())),
        typedType: typed.blob.type,
        untypedType: untyped.blob.type,
        copiedType: copied.blob.type,
        part: Array.from(new Uint8Array(await (await body(part)).arrayBuffer())),
        pickedBody: (await body('app:/cache/picked-large.bin')).size,
        copiedBody: (await body(path)).size,
        pickedImage: await store.blob('app:/cache/picked-large.bin', '', 8).catch(e => e.code),
        writtenBody: await body('app:/cache/written-large.bin').catch(e => e.code),
        refused,
      };
    } finally {
      IDBObjectStore.prototype.put = originalPut;
      store.close();
    }
  }, name);
  expect(result).toEqual({
    failures: ['QuotaExceededError', 'AbortError'],
    videoBytes: 9,
    typedBytes: [1, 2, 3, 4, 5],
    typedType: 'image/png',
    untypedType: 'image/webp',
    copiedType: 'image/png',
    part: [3, 4, 5],
    pickedBody: 10,
    copiedBody: 9,
    pickedImage: 'too-large',
    writtenBody: 'too-large',
    refused: 'stopped',
  });
}, 60_000);

// WebKit's own refusal: `put` returns, then its request fails and the transaction
// aborts. It refuses only in an ephemeral session, which a Playwright context is
// and a private window in Safari is too.
webkit('picked Files are stored together in a WebKit session that refuses a Blob', async () => {
  const result = await inPage(async () => {
    const { createFileStore } = await import('/storage-fs.js');
    const refusal = await new Promise((done, failed) => {
      const open = indexedDB.open('blob-refusal');
      open.onerror = () => failed(open.error);
      open.onupgradeneeded = () => open.result.createObjectStore('files');
      open.onsuccess = () => {
        const transaction = open.result.transaction('files', 'readwrite');
        transaction.objectStore('files').put(new Blob(['a']), 'a');
        transaction.oncomplete = () => done('stored');
        transaction.onabort = () => done(transaction.error.name);
      };
    });
    const store = createFileStore('webkit-ephemeral');
    try {
      const nine = new Uint8Array(9).fill(7);
      await store.putBlobs([
        { path: 'app:/tmp/picked/picked.png', blob: new File([new Uint8Array([1, 2, 3, 4])], 'picked.png', { type: 'image/png' }) },
        { path: 'app:/tmp/picked/picked-large.bin', blob: new File([nine], 'big.bin', { type: 'application/octet-stream' }) },
      ], undefined, 'app:/tmp/picked');
      await store.writeFile('app:/cache/written-large.bin', nine);
      const { blob } = await store.blob('app:/tmp/picked/picked.png', 'application/octet-stream');
      const pickedBody = (await store.blob('app:/tmp/picked/picked-large.bin', '', 8, 'exactBodyFrom', true)).blob.size;
      const writtenBody = await store.blob('app:/cache/written-large.bin', '', 8, 'exactBodyFrom', true).catch(e => e.code);
      return {
        refusal,
        bytes: Array.from(new Uint8Array(await store.readFile('app:/tmp/picked/picked.png'))),
        type: blob.type,
        pickedBody,
        writtenBody,
      };
    } finally { store.close(); }
  }, undefined, 'webkit');
  expect(result).toEqual({ refusal: 'UnknownError', bytes: [1, 2, 3, 4], type: 'image/png', pickedBody: 9, writtenBody: 'too-large' });
}, 60_000);
