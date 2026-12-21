import assert from 'node:assert/strict';
import { join } from 'node:path';
import { PART } from './inbox.mjs';

export async function story({ mode, launch, films, movies, box, note, out }) {
  assert.ok(['short', 'reel', 'large'].includes(mode));
  const large = mode === 'large';
  const movie = movies[large ? 1 : 0];
  const last = Math.ceil(movie.size / PART);
  let screen = await launch();
  const see = (...args) => screen.see(...args);
  const click = name => screen.click(name);
  const count = n => n.toLocaleString('en-US');
  const caption = count(movie.size) + ' bytes · ' + last + ' parts';

  async function saveView(action, fields = {}) {
    const text = await screen.read();
    assert.ok(!text.includes('/put/'));
    note(action, { ...fields, text });
  }

  async function send(n, { status = 200, quiet = false } = {}) {
    const size = Math.min(PART, movie.size - (n-1)*PART);
    await screen.enter(String(n));
    await screen.showProgress(!quiet);
    box.expect(movie, n, { status, save: mode === 'reel' && status === 200 });
    await click('Send part');
    await see('Part ' + n + ' of ' + last + (status === 200 ? ' arrived' : ' failed'));
    box.check();
    await see(status + ' · ' + (status === 200 ? 'Every byte matched the clip.' : 'The link expired. Send this part again.'));
    if (!quiet) await see(count(size) + ' of ' + count(size) + ' bytes sent');
    else assert.ok(!/ of [\d,]+ bytes sent/.test(await screen.read()));
    await saveView('part-receipt', { n, status, quiet });
  }

  await see('Send a clip');
  await click('Open saved clip');
  await see('No saved clip yet. Choose one to keep a copy.');
  note('fresh-install');

  await screen.pick(join(films, movie.name));
  await see(caption, 180000);
  await see(movie.name);
  await saveView('picked-the-file');
  await screen.enter(String(last+1));
  await click('Send part');
  await see('Enter a number from 1 to ' + last + '.');
  assert.equal(box.events.length, 0);
  note('refused-an-extra-part');

  if (large) {
    await send(last-1);
    await send(last, { quiet: true });
    return;
  }

  await screen.enter('3');
  const asked = Promise.withResolvers();
  const answer = Promise.withResolvers();
  box.expect(movie, 3, { status: 'none', beforeLink() {
    asked.resolve();
    return answer.promise;
  } });
  const limit = setTimeout(() => asked.resolve('no link request'), 20000);
  try {
    await click('Send part');
    const link = screen.waitForRequest?.(asked.promise) ?? asked.promise;
    assert.equal(await link, undefined);
    await click('Cancel');
    note('cancel-while-waiting');
  } finally {
    clearTimeout(limit);
    answer.resolve();
  }

  await send(1);
  await click('Keep local copy');
  await see('Saved on this device. You can quit and come back.');
  await see(caption);
  note('kept-a-copy');
  await send(2, { status: 403 });
  await screen.photo(join(out, 'link-expired.png'));

  screen = await launch();
  await see('To pick up after a break, keep a copy of your clip here.');
  await click('Open saved clip');
  await see('Saved on this device. You can quit and come back.');
  await see(caption);
  await saveView('found-the-copy-after-a-restart');
  await send(2);
  await screen.photo(join(out, 'tried-part-two-again.png'));
  if (mode === 'reel') for (let n = 3; n < last; n++) await send(n);
  await send(last, { quiet: true });
}
