import assert from 'node:assert/strict';

export function onNative(s, box) {
  async function received(promise) {
    const r = await promise;
    if (r?.error || r?.landError || r?.refused || r?.delivery === 'unsupported' || r?.crash?.length)
      throw new Error(JSON.stringify(r));
    return r;
  }

  async function words() {
    const { nodes } = await received(s.tree());
    return nodes.filter(n => !n.inactive && !n.unshown).flatMap(n => n.props.text ?? []);
  }

  async function tick() {
    box.check();
    await received(s.clock('+40'));
    await new Promise(done => setTimeout(done, 25));
  }

  async function until(check, what, timeout = 20_000) {
    const stop = performance.now() + timeout;
    do {
      if (await check()) return;
      await tick();
    } while (performance.now() < stop);
    throw new Error('Waiting for ' + what + '. Screen reads ' + (await words()).join(' / '));
  }

  const click = async label => {
    let button;
    await until(async () => {
      button = await s.find(label, false);
      return button && !button.props.disabled;
    }, label);
    await received(s.tap(button.id));
  };
  const prop = async (field, name) => (await s.find(field)).props[name];

  return {
    see: (line, timeout) => until(async () => (await words()).includes(line), line, timeout),
    click,
    read: async () => (await words()).join('\n'),
    photo: path => received(s.screenshot(path)),
    async enter(value) {
      await click('number');
      const key = key => received(s.type('number', { key }));
      const old = await prop('number', 'value');
      assert.ok(typeof old === 'string' && old.length < 5);
      await key('End');
      for (const _ of old) await key('Backspace');
      await received(s.type('number', value));
      await until(async () => await prop('number', 'value') === value, 'part number ' + value);
    },
    async showProgress(on) {
      const checked = async () => await prop('progress', 'checked') ?? false;
      if (await checked() !== on) await click('progress');
      await until(async () => await checked() === on, 'progress ' + on);
    },
    async pick(path) {
      await click('Choose clip…');
      await received(s.type('@pick', path + '\n'));
    },
    async waitForRequest(signal) {
      let done = false;
      const result = signal.then(value => { done = true; return value; });
      while (!done) await tick();
      return result;
    },
  };
}
