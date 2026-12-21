// Run from the repository root with the main and candidate Exact executables.
import assert from 'node:assert/strict';
import {execFileSync, spawnSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join, posix, resolve} from 'node:path';
import {chromium} from 'playwright-core';

const [main, candidate] = process.argv.slice(2).map(path => resolve(path));
assert(candidate, 'Run node web/tests/link-accents.mjs MAIN_EXACT CANDIDATE_EXACT');
const root = mkdtempSync(join(tmpdir(), 'exact-link-'));
const reference = 'var(--exact-accent';
const property = '--exact-accent:';
const failures = [];
let publication = 0;

function publish(binary, app, mode) {
  const out = join(root, String(++publication));
  const args = ['--static-web', 'build', app, '--out', out];
  if (mode === 'development') args.push('--dev');
  const run = spawnSync(binary, args, {encoding:'utf8', maxBuffer:128 << 20});
  if (run.error) throw run.error;
  assert(!run.signal, `${app} ${mode} ${run.signal} ${run.stderr}`);
  if (run.status) {
    assert.match(run.stdout, /^(findings|environment):/);
    return {refused:run.stdout.split('\n')[0]};
  }
  const files = new Map();
  for (const file of readdirSync(out, {recursive:true})) {
    if (/\.(html|css|m?js)$/.test(file)) files.set(file, readFileSync(join(out, file), 'utf8'));
  }
  assert(files.has('index.html') || [...files.keys()].some(file => file.endsWith('.html')), app);
  return {files, out};
}

// Walk the published paths, including the integrity maps and the region
// manifests inside loaders. A navigation to another HTML document starts over.
function reachable(files, document) {
  const paths = new Set([document]);
  for (const file of paths) {
    for (const [, path] of files.get(file).matchAll(/["'`]([^"'\s`]+?\.(?:m?js|css))(?:[?#][^"'`]*)?["'`]/g)) {
      const relative = posix.join(posix.dirname(file), path);
      const absolute = path.replace(/^\//, '');
      if (files.has(absolute)) paths.add(absolute);
      else if (files.has(relative)) paths.add(relative);
    }
  }
  return paths;
}

function checkSites(text, wanted) {
  const errors = [];
  let count = 0;
  for (const match of text.matchAll(/accent-color:([^;{}"']+);/g)) {
    const value = match[1];
    const colour = value === 'auto' ? 'initial' : value.includes(reference) ? 'inherit' : value;
    const companion = property + colour + ';';
    const next = text.slice(match.index + match[0].length);
    if (wanted && !next.startsWith(companion)) errors.push(`missing ${companion} at ${match.index}`);
    count++;
  }
  const actual = text.split(property).length - 1;
  if (actual !== (wanted ? count : 0)) errors.push(`${actual} properties for ${count} sites, reference=${wanted}`);
  for (const link of text.matchAll(/var\(--exact-link(?:text)?,\s*/g)) {
    if (!text.startsWith(reference, link.index + link[0].length)) errors.push(`nonliteral link at ${link.index}`);
  }
  return errors;
}

function check(files, label, totals) {
  const readers = new Map();
  for (const document of files.keys()) {
    if (!document.endsWith('.html')) continue;
    const paths = [...reachable(files, document)];
    const wants = paths.some(path => files.get(path).includes(reference));
    const has = paths.some(path => files.get(path).includes(property));
    totals.documents++;
    totals[has ? 'with' : 'without']++;
    if (wants) totals.references++;
    for (const path of paths) {
      const text = files.get(path);
      if (text.includes('accent-color:')) {
        const first = readers.get(path);
        if (!first) readers.set(path, {document, wants});
        else if (first.wants !== wants && !first.reported) {
          failures.push(`${label} shared site in ${path}, ${first.document} requires ${first.wants}, ${document} requires ${wants}`);
          first.reported = true;
        }
      }
      const errors = checkSites(text, wants);
      if (errors.length) failures.push(`${label} ${document} in ${path} ${errors.join(', ')}`);
    }
  }
}

const paint = {
  nested:['a', false], tint:['a', false], live:['a', true], theme_tint:['a', false],
  platform:['a', false], platform_ink:['a', false], platform_named:['a', false], platform_tint:['a', false],
  namediconlinkfirst:['a svg path', true], nakedslot:['a', false],
  plain:['a', false], state:['a', true],
};

async function colours(browser, files, name) {
  const [selector, flip] = paint[name];
  // A bare string slot can be refused by activation. Measure the initial markup.
  const page = await browser.newPage({javaScriptEnabled:name !== 'nakedslot'});
  try {
    await page.route('**/*', route => {
      const path = new URL(route.request().url()).pathname.slice(1) || 'index.html';
      if (!files.has(path)) return route.abort();
      return route.fulfill({body:files.get(path), contentType:path.endsWith('.html') ? 'text/html' : path.endsWith('.css') ? 'text/css' : 'text/javascript'});
    });
    await page.goto('http://localhost/');
    const read = () => page.locator(selector).evaluateAll(nodes => nodes.map(node => {
      const style = getComputedStyle(node);
      return node.localName === 'path' ? style.fill : style.color;
    }));
    const values = [await read()];
    assert(values[0].length, name);
    if (flip) {
      await page.getByText('Flip', {exact:true}).click({timeout:5000});
      values.push(await read());
    }
    const system = await page.evaluate(() => {
      const span = document.createElement('span');
      span.style.color = 'LinkText';
      document.body.append(span);
      return getComputedStyle(span).color;
    });
    return {values, system};
  } finally {
    await page.close();
  }
}

async function seeds(browser, files) {
  const accent = 'accent-color:#654321ff;';
  const pair = accent + property + '#654321ff;';
  assert.deepEqual(checkSites(pair + pair, true), []);
  assert(checkSites(pair + accent, true).some(s => s.startsWith('missing')));
  assert(checkSites(pair, false).length);
  const html = files.get('index.html');
  const changed = html.replace(reference, 'var(--exact-"+"accent');
  assert.notEqual(changed, html);
  assert(checkSites(changed, true).some(s => s.startsWith('nonliteral')));
  const altered = new Map(files).set('index.html', changed);
  const original = await colours(browser, files, 'state');
  assert.notDeepEqual(original.values[0], original.values[1]);
  assert.deepEqual(await colours(browser, altered, 'state'), original);
  console.log('Rejected one missing property, one unused property and a runtime concatenation with identical paint');
}

async function run() {
  const apps = execFileSync('git', ['ls-files', '-z', '*/app.json'], {encoding:'utf8'}).split('\0').filter(Boolean).map(dirname);
  const sources = readFileSync(new URL('./fixtures/link-accents.txt', import.meta.url), 'utf8');
  const fixtures = new Map();
  for (const block of sources.split(/^=== /m).slice(1)) {
    const [name, ...lines] = block.trim().split('\n');
    const [source, forma] = lines.join('\n').split('\n--- app.forma\n');
    const app = join(root, name);
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), JSON.stringify({name:'Links', app:{id:'org.example.links', name:'Links'}}));
    writeFileSync(join(app, 'app.contract'), source + '\n');
    if (forma) writeFileSync(join(app, 'app.forma'), forma + '\n');
    fixtures.set(name, app);
  }
  for (const name of Object.keys(paint)) assert(fixtures.has(name), name);
  const browser = await chromium.launch(process.env.CHROME ? {executablePath:process.env.CHROME} : {channel:'chrome'});
  try {
    console.log('Chrome', browser.version());
    for (const mode of ['release', 'development']) {
      const totals = {documents:0, with:0, without:0, references:0};
      for (const [name, app] of fixtures) {
        const {files, refused} = publish(candidate, app, mode);
        if (refused) {
          failures.push(`${mode} ${name} refused ${refused}`);
          continue;
        }
        check(files, `${mode} ${name}`, totals);
        if (!paint[name]) continue;
        const before = await colours(browser, publish(main, app, mode).files, name);
        const after = await colours(browser, files, name);
        const expected = name === 'plain' ? [[after.system]] : before.values;
        console.log(mode, name, 'main', JSON.stringify(before.values), 'candidate', JSON.stringify(after.values));
        if (JSON.stringify(after.values) !== JSON.stringify(expected)) failures.push(`${mode} ${name} paint`);
        if (name === 'state' && mode === 'release') await seeds(browser, files);
      }
      console.log(mode, fixtures.size, 'fixtures', totals);
      let published = 0, unchanged = 0;
      for (const app of apps) {
        const before = publish(main, app, mode);
        const after = publish(candidate, app, mode);
        if (before.refused !== after.refused) failures.push(`${mode} ${app} changed admission`);
        if (after.refused) continue;
        published++;
        check(after.files, `${mode} ${app}`, totals);
        if (before.files) {
          const documents = files => [...files.keys()].filter(path => path.endsWith('.html')).sort();
          assert.deepEqual(documents(after.files), documents(before.files), app);
          if (![...before.files.values()].some(text => text.includes(reference))) {
            const names = out => readdirSync(out, {recursive:true, withFileTypes:true})
              .filter(f => f.isFile()).map(f => join(f.parentPath, f.name).slice(out.length + 1)).sort();
            const expected = names(before.out);
            assert.deepEqual(names(after.out), expected, app);
            for (const file of expected) {
              if (!readFileSync(join(before.out, file)).equals(readFileSync(join(after.out, file)))) {
                failures.push(`${mode} ${app} changed ${file} without an accent reference`);
              }
            }
            unchanged++;
          }
        }
      }
      console.log(mode, published, 'of', apps.length, 'apps published,', unchanged, 'checked for byte identity, totals including fixtures', totals);
    }
  } finally {
    await browser.close();
  }
  for (const error of failures) console.error(error);
  assert.equal(failures.length, 0, 'All accent sites and painted links must agree');
}

try {
  await run();
} finally {
  rmSync(root, {recursive:true, force:true});
}
