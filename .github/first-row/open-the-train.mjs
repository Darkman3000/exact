// Give just the app's launch the meter settings. main, open and the touch
// driver all come from the release tag. Plain visits use the CLI directly.
import assert from 'node:assert/strict';
import { realpathSync } from 'node:fs';
import { here } from './capture.mjs';

assert.equal(JSON.parse(await Bun.file('app.json').text()).id, 'org.example.rowvisit');
const [settings, ...args] = process.argv.slice(2);
const driver = process.env.EXACT + '/scripts';
const { toolDrive } = await import(driver + '/tool-drive.mjs');
const { main, open } = await import(driver + '/agent.mjs');
let used = false;
const code = await main(await toolDrive('agent', args), {
  open(options) {
    assert(!used && options.host === 'ios' && options.app === process.cwd());
    used = true;
    assert(options.env.EXACT_AGENT === 'live' && options.touch === 'platform');
    const entries = Object.entries(JSON.parse(settings));
    const { DYLD_INSERT_LIBRARIES: file, ...meter } = Object.fromEntries(entries.map(([k, v]) => {
      assert(k.startsWith('SIMCTL_CHILD_'));
      return [k.slice(13), v];
    }));
    if (!entries.length) return open(options);
    assert.equal(file, realpathSync(here + '/meter.dylib'));
    assert.deepEqual(Object.keys(meter).sort(), ['CLOCK_MARKS', 'METER', 'STACKS'].map(k => 'FIRST_REPLY_' + k));
    return open({ ...options, env: { ...options.env, ...meter, DYLD_INSERT_LIBRARIES: file } });
  },
});
assert(used);
process.exit(code);
