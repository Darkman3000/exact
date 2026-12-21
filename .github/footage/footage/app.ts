import type { Answer, Args, Result, Source, Storage } from './app.contract.d.ts';

const ORIGIN = 'http://127.0.0.1:18743';
const PART = 5 * 1024 * 1024;
const SAVED = 'app:/data/saved.bin';
const INCOMING = 'app:/data/incoming.bin';

export const appId = 'org.example.footage';
export const grants = [
  'fs.read app:/tmp/picked',
  'fs.read ' + INCOMING,
  'fs.read ' + SAVED,
  'fs.write ' + INCOMING,
  'fs.write ' + SAVED,
  'net.fetch ' + ORIGIN,
  'net.fetch http://127.0.0.1:8333',
].join('\n');

type Handlers = {
  [S in Source]: (args: Args<S>, storage: Storage) => Result<S> | Promise<Result<S>>;
};

type Receipt = Result<'sendPart'>;

function count(n: number) {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

function clip(path: string, name: string, size: number) {
  const parts = Math.ceil(size / PART);
  const caption = `${count(size)} bytes · ${parts} ${parts === 1 ? 'part' : 'parts'}`;
  return { path, name, size, caption, saved: path === SAVED };
}

function notice(caption: string) {
  return { path: '', name: '', size: 0, caption, saved: false };
}

const handlers: Handlers = {
  async selectClip([path, name], { fs }) {
    if (!path) return notice('Choose a clip to get started.');
    const { size } = await fs.stat(path);
    if (!size) return notice('This file is empty. Choose a clip with video in it.');
    return clip(path, name, size);
  },

  async keepClip([path, size], { fs }) {
    await fs.copyFile(path, INCOMING);
    if ((await fs.stat(INCOMING)).size !== size) {
      return notice('The clip changed while you copied it. Pick it again.');
    }
    await fs.rename(INCOMING, SAVED);
    return clip(SAVED, 'Saved clip', size);
  },

  async openClip([], { fs }) {
    try {
      return clip(SAVED, 'Saved clip', (await fs.stat(SAVED)).size);
    } catch (e) {
      if (e instanceof Error && 'code' in e && e.code === 'ENOENT') {
        return notice('No saved clip yet. Choose one to keep a copy.');
      }
      throw e;
    }
  },

  async sendPart([path, size, entry, showProgress, attempt]) {
    let meter = '';
    let loaded = 0;
    let fraction = 0;
    let invalidProgress = false;

    function receipt(title: string, detail: string): Receipt {
      return { title, detail, meter, fraction };
    }

    if (!path) return receipt('', '');
    const n = Number(entry);
    const last = Math.ceil(size / PART);
    if (!Number.isInteger(n) || n < 1 || n > last) {
      return receipt('Check the part number', `Enter a number from 1 to ${last}.`);
    }

    const start = (n - 1) * PART;
    const end = Math.min(start + PART, size);
    const init = {
      method: 'PUT',
      exactBodyFrom: n === last ? { path, start } : { path, start, end },
      exactTimeout: 120000,
    };
    const label = `Part ${n} of ${last}`;

    function reply(status: number, text: string, headers?: Headers) {
      const title = status >= 200 && status < 300 ? label + ' arrived' : label + ' failed';
      const reason = text.match(/<Code>([A-Za-z0-9]+)<\/Code>/)?.[1];
      const detail = headers?.get('ETag') ?? reason ?? 'No part receipt in the response';
      return receipt(title, `${status} · ${detail}`);
    }

    const grant = await fetch(`${ORIGIN}/link/${size}/${n}?attempt=${attempt}`, { cache: 'no-store' });
    if (!grant.ok) return receipt('Couldn’t get an upload link', await grant.text());
    const url = await grant.text();

    if (!showProgress) {
      const response = await fetch(url, init);
      return reply(response.status, await response.text(), response.headers);
    }

    return fetch<Receipt>(url, {
      ...init,
      exactUploadProgress: true,
      exactStream(event) {
        if (event.type === 'progress') {
          const { loaded: sent, total } = event;
          if (sent !== undefined && Number.isSafeInteger(sent) && event.lengthComputable &&
            total === end - start && sent >= loaded && sent <= total) {
            meter = `${count(sent)} of ${count(total)} bytes sent`;
            loaded = sent;
            fraction = sent / total;
          } else {
            invalidProgress = true;
          }
        }
        if (invalidProgress) return receipt('Unexpected upload progress', `Expected ${end - start} bytes in this part.`);
        if (event.type === 'progress') return receipt(label, 'Sending…');
        if (event.type === 'load' && event.status !== undefined) {
          const text = typeof event.data === 'string' ? event.data : new TextDecoder().decode(event.data);
          return reply(event.status, text, event.headers);
        }
        return receipt(label + ' stopped', event.kind ?? event.type);
      },
    });
  },
};

export const answer: Answer = (source, args, _, storage) => handlers[source](args, storage);
