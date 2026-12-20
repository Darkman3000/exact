import assert from 'node:assert/strict';
import { once } from 'node:events';
import { openSync, closeSync, writeFileSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { gzipSync } from 'node:zlib';
import { here, stamp, within } from './capture.mjs';

export function drive(udid, dir, setting, log) {
  const script = setting ? [here + '/open-the-train.mjs', JSON.stringify(setting)] : [process.env.EXACT + '/scripts/agent.mjs'];
  const args = [...script, 'ios', '--app', process.cwd(), '--sim', udid, '--live', '--touch', 'platform', '--json', '--stdin'];
  const d = openSync(dir + '/agent.log', 'wx');
  const child = spawn(process.execPath, args, { stdio: ['pipe', 'pipe', d] });
  closeSync(d);
  const end = once(child, 'close');
  let waiting, failure, total = 0;
  const lines = [];
  function fail(e) { failure ??= e; waiting?.reject(failure); }
  child.stdin.on('error', fail);
  end.then(([code]) => {
    if (code !== 0 || waiting) fail(Error('Drive stopped with exit code ' + code));
  }, fail);
  log({ child: child.pid, args });
  createInterface({ input: child.stdout, crlfDelay: Infinity }).on('line', line => {
    const when = stamp();
    try {
      assert((total += Buffer.byteLength(line)) <= 256e6);
      lines.push(line);
      assert(waiting, 'Unexpected output');
      const value = JSON.parse(line);
      assert(!value.error, String(value.error));
      log({ reply: lines.length, when });
      waiting.resolve(value);
      waiting = undefined;
    } catch (e) { fail(e); }
  });
  return {
    ask(op, ms = 90_000) {
      if (failure) throw failure;
      assert(!waiting && !op.includes('\n'));
      return within(new Promise((resolve, reject) => {
        waiting = { resolve, reject };
        log({ op, expects: lines.length + 1 });
        child.stdin.write(op + '\n');
      }), ms, op);
    },
    async close() {
      child.stdin.end();
      try {
        const exit = await within(end, 90_000, 'CLI exit');
        log({ exit });
        if (failure) throw failure;
      } finally {
        if (child.exitCode === null && child.signalCode === null) {
          child.kill();
          await within(end, 30_000, 'CLI stop').catch(e => log({ failure: String(e) }));
        }
        writeFileSync(dir + '/agent.jsonl.gz', gzipSync(lines.join('\n') + '\n'), { flag: 'wx' });
      }
    },
  };
}
