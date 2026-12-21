import {afterAll, beforeAll, expect, test} from 'bun:test';
import {existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {brotliCompressSync, constants} from 'node:zlib';
import {basename, join, resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady, webPublisher} from './support/browser.mjs';
import attributes from './fixtures/idref-attributes.json';

const root = resolve(import.meta.dir, '../..');
const modes = ['release', 'development'];
let temp, browser, server, send, publisher, publication = 0;

async function publish(mode, source, style, data) {
  const name = String(++publication);
  const app = join(temp, name);
  const out = join(temp, name+'-'+mode);
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    name:'ID references', app:{id:'idref.fixture', name:'ID references'}, userInterfaceStyle:style, data,
  }));
  writeFileSync(join(app, 'app.contract'), source);
  const args = [publisher,'--static-web','build',app,'--out',out,'--json'];
  if (mode === 'development') args.push('--dev');
  const run = Bun.spawn(args, {cwd:root, stdout:'pipe', stderr:'inherit'});
  const report = await new Response(run.stdout).json();
  return {report, code:await run.exited, out};
}

function accepted(product) {
  expect(product.code, JSON.stringify(product.report.findings)).toBe(0);
  return product.out;
}

beforeAll(async () => {
  temp = mkdtempSync(join(tmpdir(), 'exact-idref-'));
  publisher = webPublisher(process.env.EXACT_IDREF_PUBLISHER);
  server = Bun.serve({
    hostname:'127.0.0.1',
    port:0,
    fetch(request) {
      const url = new URL(request.url);
      // Route links use the publisher's canonical paths. Associate each direct
      // entry with its publication through the host, without rewriting HTML.
      const file = join(temp, url.hostname.split('.')[0], url.pathname, 'index.html');
      if (!existsSync(file)) return new Response(null, {status:404});
      const headers = {'cache-control':'no-store'};
      if (url.searchParams.has('cold')) headers['content-security-policy'] = "script-src 'none'";
      return new Response(Bun.file(file), {headers});
    },
  });
  browser = await cdpBrowser({args:['--host-resolver-rules=MAP *.localhost 127.0.0.1']});
  const {sessionId} = await browser.page('about:blank');
  send = (method, params = {}) => browser.cdp.send(method, params, sessionId);
}, 120000);

afterAll(async () => {
  await browser?.close();
  server?.stop();
  if (temp) rmSync(temp, {recursive:true, force:true});
});

async function evaluate(expression) {
  const value = await send('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
  if (value.exceptionDetails) throw Error(value.exceptionDetails.exception?.description ?? value.exceptionDetails.text);
  return value.result.value;
}

async function open(out, {path = '/', cold = false, ready = 'true'} = {}) {
  const address = `http://${basename(out)}.localhost:${server.port}${path}${cold ? '?cold' : ''}`;
  await send('Page.navigate', {url:address});
  await fixtureReady({evaluate}, address,
    `location.href===${JSON.stringify(address)}&&document.readyState==='complete'&&(${ready})`);
}

const query = id => `document.querySelector('[data-testid="${id}"]')`;
const click = id => evaluate(`${query(id)}.click(); true`);
const active = id => `typeof ${query(id)}?.onclick === 'function'`;
const sizes = bytes => [bytes.length, brotliCompressSync(bytes, {params:{
  [constants.BROTLI_PARAM_QUALITY]:11, [constants.BROTLI_PARAM_LGWIN]:22,
}}).length];

test('reused routed components bind their own keyed values and indices', async () => {
  const source = `routes nav:
  tab today "/":
    other "/other"
  tab diary "/diary"
component App:
  state flipped = false
  action flip:
    flipped = !flipped
  view:
    column:
      button "Flip" press=flip testId="flip"
      Chart(bars=(flipped ? [3, 2, 1] : [1, 2, 3]))
      Chart(bars=[4, 5, 6])

component Chart(bars: number[]):
  view:
    column:
      for v, i in bars key=i:
        column:
          text \`\${i}=\${v}\` testId="chart-row"
          for multiplier, j in [1, 2] key=j:
            text \`\${i}.\${j}=\${v * multiplier}\` testId="nested-row"
`;
  for (const mode of modes) {
    const out = accepted(await publish(mode, source));
    await open(out, {ready: `!!${query('flip')}`});
    const selector = `document.querySelectorAll('[data-testid="chart-row"]')`;
    const values = () => evaluate(`Array.from(${selector}, node => node.textContent)`);
    expect(await values()).toEqual(['0=1', '1=2', '2=3', '0=4', '1=5', '2=6']);
    await evaluate(`window.chartRows = Array.from(${selector}); true`);
    await click('flip');
    expect(await values()).toEqual(['0=3', '1=2', '2=1', '0=4', '1=5', '2=6']);
    expect(await evaluate(`Array.from(document.querySelectorAll('[data-testid="nested-row"]'), node => node.textContent)`)).toEqual([
      '0.0=3', '0.1=6', '1.0=2', '1.1=4', '2.0=1', '2.1=2',
      '0.0=4', '0.1=8', '1.0=5', '1.1=10', '2.0=6', '2.1=12',
    ]);
    expect(await evaluate(`Array.from(${selector}).every((node, index) => node === chartRows[index])`)).toBe(true);
  }
});

const panes = ['one', 'two', 'three', 'four'];
function paneApp({route = true, alert = true, prefixes = panes, reference = '\`${prefix}-confirmation\`'} = {}) {
  const view = prefixes.map(name => `      Pane(prefix=("" + "${name}"))`).join('\n');
  return `${route ? `routes nav:
  tab home "/"
  tab other "/other"
` : ''}component App:
${route ? `  action pick(tab: string):
    nav = select(nav, tab)
` : ''}  view:
    main:
${route ? `      button "Other" press=pick("other") testId="other"
      text nav.tab testId="route"
` : ''}${view}
component Pane:
  props:
    prefix: string
  state draft = ""
  state divisor = 0
  action write(value: string):
    draft = value
  action reveal:
    showModal(\`${'${prefix}'}-confirmation\`)
  action refuse:
    showModal(\`${'${prefix}'}-confirmation\`)
    draft = "refused"
    divisor = 1 / divisor
  action clear:
    draft = ""
  view:
    column:
      input value=draft input=write aria-label=prefix testId=\`${'${prefix}'}-draft\`
      text draft testId=\`${'${prefix}'}-echo\`
      button "Open" press=reveal testId=\`${'${prefix}'}-open\`
      button "Refuse" press=refuse testId=\`${'${prefix}'}-refuse\`
      dialog role="${alert ? 'alertdialog' : 'dialog'}" id=\`${'${prefix}'}-confirmation\` testId=\`${'${prefix}'}-dialog\`:
        text "Clear draft?" id=\`${'${prefix}'}-title\` testId=\`${'${prefix}'}-title\`
        button "Keep draft" command="close" commandfor=${reference} testId=\`${'${prefix}'}-keep\`
        button "Clear" press=clear command="close" commandfor=${reference} testId=\`${'${prefix}'}-clear\`
`;
}

async function relations() {
  return evaluate(`[...document.querySelectorAll('dialog')].map(dialog => [
    dialog.id, ...[...dialog.querySelectorAll('button')].map(e => e.getAttribute('commandfor')),
  ])`);
}

async function edit(id, text) {
  await evaluate(`${query(id)}.focus(); true`);
  await send('Input.insertText', {text});
}

test('each routed pane opens and closes its own dialog and clears its own draft', async () => {
  const expected = panes.map(name => Array(3).fill(name+'-confirmation'));
  for (const mode of modes) {
    const out = accepted(await publish(mode, paneApp({alert:false})));
    await open(out, {cold:true, path:'/other'});
    expect(await relations()).toEqual(expected);
    await open(out, {ready: `!!${query('other')}`});
    await click('other');
    await fixtureReady({evaluate}, 'other route',
      `location.pathname==='/other'&&${query('route')}?.textContent==='other'`);
    expect(await relations()).toEqual(expected);
    for (const name of panes) await edit(name+'-draft', name);
    const drafts = () => evaluate(`[...document.querySelectorAll('input')].map(e=>e.value)`);
    const dialogs = () => evaluate(`[...document.querySelectorAll('dialog[open]')].map(e=>e.id)`);
    expect(await drafts()).toEqual(panes);
    for (const [index, name] of panes.entries()) {
      await click(name+'-refuse');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i < index ? '' : pane));
      await click(name+'-open');
      expect(await dialogs()).toEqual([name+'-confirmation']);
      await click(name+'-keep');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i < index ? '' : pane));
      await click(name+'-open');
      await click(name+'-clear');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i <= index ? '' : pane));
    }
  }
}, 90000);

const alerts = `component App:
  view:
    column:
      button "Open one" command="show-modal" commandfor="one-dialog" testId="one-open"
      button "Open two" command="show-modal" commandfor="two-dialog" testId="two-open"
      Alert(target="one-dialog", prefix=("" + "one"))
      Alert(target="two-dialog", prefix=("" + "two"))
component Alert:
  props:
    target: string
    prefix: string
  view:
    dialog id=target role="alertdialog":
      text "Clear draft?" id=\`${'${prefix}'}-title\` testId=\`${'${prefix}'}-title\`
      button "Keep draft" command="close" commandfor=target testId=\`${'${prefix}'}-keep\`
`;

test('both alert dialogs take their accessible name from their own constant title', async () => {
  for (const mode of modes) {
    const out = accepted(await publish(mode, alerts));
    const titles = () => evaluate(`[...document.querySelectorAll('dialog')].map(e=>[
      e.getAttribute('aria-labelledby'), e.querySelector('[data-testid$=-title]').id,
    ])`);
    const expected = [['one-title', 'one-title'], ['two-title', 'two-title']];
    await open(out, {cold:true});
    expect(await titles()).toEqual(expected);
    await open(out);
    expect(await titles()).toEqual(expected);
    for (const name of panes.slice(0,2)) {
      await click(name+'-open');
      const {nodes} = await send('Accessibility.getFullAXTree');
      const announced = nodes.filter(node => !node.ignored && node.role?.value === 'alertdialog')
        .map(node => [node.name?.value, node.name?.sources?.find(source => source.attribute === 'aria-labelledby')
          ?.attributeValue?.relatedNodes?.map(related => related.idref)]);
      expect(announced).toEqual([['Clear draft?', [name+'-title']]]);
      await click(name+'-keep');
    }
  }
}, 90000);

function referenceApp(attribute, {row = false, live = false, count = 8, target = true, marker = true, retained = 0, changesId = false} = {}) {
  const name = row ? 'row.key' : '"one"';
  const targetMarker = marker ? ` testId=\`target-${'${'+name+'}'}\`` : '';
  const targetTag = ['commandfor', 'popovertarget'].includes(attribute)
    ? 'column popover="manual" width=20 height=20 background-color="Canvas"' : 'text "Label" role="option"';
  const ref = `button "Reference" ${attribute}="target" testId=\`ref-${'${'+name+'}'}\``;
  const elements = [ref, ...(target ? [`${targetTag} id="target"${targetMarker}`] : [])];
  const content = row
    ? [`for row in [${Array.from({length:count}, (_, i) => `Item(key=${i})`).join(', ')}] key=row.key:`,
       '  column:', ...elements.map(line => '    '+line)]
    : [...elements, ...Array.from({length:retained}, (_,i) => `text "Held" testId="held-${i}"`)];
  return `${row ? 'type Item = { key: number }\n' : ''}component App:
${live ? `  state tick = 0
  state divisor = 0
  action advance:
    tick = tick + 1
  action quiet:
    setScheme("system")
    tick = tick
  action refuse:
    tick = tick + 1
    divisor = 1 / divisor
` : ''}  view:
    column:
${live ? `      button "Advance" press=advance testId="advance"
      button "Quiet" press=quiet testId="quiet"
      button "Refuse" press=refuse testId="refuse"
      text tick.toString() testId="tick"${changesId ? ' id=(tick == 0 ? "old" : "new")' : ''}
` : ''}      text "function each(" testId="authored-marker"
${content.map(line => '      '+line).join('\n')}
`;
}

async function reading(attribute, property) {
  return evaluate(`(() => {
    const ref = [...document.querySelectorAll('[data-testid^=ref-]')];
    return ref.map(e => {
      const target = document.getElementById(e.getAttribute(${JSON.stringify(attribute)}));
      const reflected = e[${JSON.stringify(property)}];
      const native = Array.isArray(reflected) ? (reflected[0] ?? null) : (reflected ?? null);
      return [e.dataset.testid, !!target, target?.dataset.testid ?? null, !!native, native?.dataset.testid ?? null];
    });
  })()`);
}

async function referenceWrites() {
  return evaluate(`(() => {
    const observer = new MutationObserver(()=>{});
    observer.observe(document.body,{subtree:true,attributes:true,attributeFilter:['aria-controls','id']});
    const started = performance.now();
    const writes = ['quiet','advance','refuse'].map(name=>{
      document.querySelector('[data-testid='+name+']').click();
      return observer.takeRecords().length;
    });
    observer.disconnect();
    return {writes, ms:performance.now()-started, tick:document.querySelector('[data-testid=tick]').textContent};
  })()`);
}

function unchangedReferences(result) {
  expect(result.writes).toEqual([0,0,0]);
}

test('native references retain row locality through accepted and refused turns', async () => {
  let admitted = 0;
  for (const mode of modes) {
    for (const [attribute,, property] of attributes) {
      const out = accepted(await publish(mode, referenceApp(attribute, {row:true, live:true, count:2})));
      const expected = ['0','1'].map(i => ['ref-'+i, true, 'target-'+i, true, 'target-'+i]);
      await open(out, {cold:true});
      expect(await reading(attribute, property)).toEqual(expected);
      await open(out, {ready:active('advance')});
      await click('advance');
      expect(await evaluate(`${query('authored-marker')}.textContent`)).toBe('function each(');
      expect(await reading(attribute, property)).toEqual(expected);
      admitted++;
    }
    for (const row of [false, true]) {
      for (const count of [8,64]) {
        const out = accepted(await publish(mode, referenceApp('aria-controls', {row, live:true, count, retained:row ? 0 : count})));
        await open(out, {ready:active('advance')});
        const before = await reading('aria-controls', 'ariaControlsElements');
        expect(before).toHaveLength(row ? count : 1);
        expect(before.every(([,found,target,native,reflected])=>found && native && target===reflected)).toBe(true);
        expect(await evaluate(`document.querySelectorAll('[data-testid^=held-]').length`)).toBe(row ? 0 : count);
        const result = await referenceWrites();
        unchangedReferences(result);
        expect(result.tick).toBe('1');
        expect(await reading('aria-controls', 'ariaControlsElements')).toEqual(before);
        console.log(mode, row ? 'keyed' : 'unconditional', count, result);
      }
    }
    const seed = accepted(await publish(mode, referenceApp('aria-controls', {live:true, changesId:true})));
    await open(seed, {ready:active('advance')});
    const extra = await referenceWrites();
    expect(extra.writes).toEqual([0,1,0]);
    expect(() => unchangedReferences(extra)).toThrow();
  }
  expect(admitted).toBe(12);
}, 120000);

test('the reference observer distinguishes a missing target from an unmarked target', async () => {
  for (const mode of modes) {
    const unmarked = accepted(await publish(mode, referenceApp('aria-controls', {marker:false})));
    const missing = accepted(await publish(mode, referenceApp('aria-controls', {marker:false})));
    const path = join(missing,'index.html');
    const html = readFileSync(path,'utf8');
    const anchor = ' id="target"';
    expect(html.split(anchor)).toHaveLength(2);
    writeFileSync(path, html.replace(anchor, ' id="other"'));

    await open(unmarked, {cold:true});
    const present = await reading('aria-controls', 'ariaControlsElements');
    expect(present).toEqual([['ref-one', true, null, true, null]]);
    await open(missing, {cold:true});
    const absent = await reading('aria-controls', 'ariaControlsElements');
    expect(absent).toEqual([['ref-one', false, null, false, null]]);
    expect(() => expect(absent).toEqual(present)).toThrow();
  }
}, 90000);

function inkApp(live, destructive) {
  return `component App:
${live ? `  state tick = 0
  action advance:
    tick = tick + 1
` : ''}  view:
    column:
      button "Clear"${destructive ? ' destructive=true' : ''} testId="ink"${live ? ' press=advance' : ''}
      button "Remove" color="#102030" destructive=${live === 'branch' ? '(tick == 1)' : 'true'} testId="custom"
      text ${live ? 'tick.toString()' : '"Static"'}
${live === 'branch' ? `      if tick == 1:
        list listStyle="grouped":
          section:
            button "Delete" destructive=true testId="grouped"
` : ''}`;
}

test('destructive ink follows dark, light and system schemes without changing document scheme', async () => {
  const schema = await Bun.file(join(root, 'kernel/tables/schema.json')).json();
  const [, , , , , , light, dark] = schema.colors.find(row => row[0] === 'system-red');
  const ink = id => evaluate(`[${query(id)}.getAttribute('data-destructive'),getComputedStyle(${query(id)}).color]`);
  const palette = {light, dark};
  for (const mode of modes) {
    for (const live of [false, 'counter', 'branch']) {
      const branch = live === 'branch';
      for (const manifest of ['light','dark',undefined]) {
        const control = accepted(await publish(mode, inkApp(live, false), manifest));
        const out = accepted(await publish(mode, inkApp(live, true), manifest));
        const ready = live ? active('ink') : 'true';
        for (const preference of ['light','dark']) {
          await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:preference}]});
          await open(control, {ready});
          const scheme = await evaluate('getComputedStyle(document.documentElement).colorScheme');
          if (branch) await click('ink');
          const groupedColor = branch && await evaluate(`getComputedStyle(${query('grouped')}).color`);
          await open(out, {ready});
          expect(await ink('custom')).toEqual([branch ? 'false' : 'true','rgb(16, 32, 48)']);
          if (live) {
            await click('ink');
            expect(await ink('custom')).toEqual(['true','rgb(16, 32, 48)']);
          }
          if (branch) {
            expect(await ink('grouped')).toEqual(['true',groupedColor]);
            await click('ink');
            expect(await ink('custom')).toEqual(['false','rgb(16, 32, 48)']);
          }
          const [r,g,b] = palette[manifest ?? preference].slice(1).match(/../g).map(byte=>parseInt(byte,16));
          expect(await evaluate(`[getComputedStyle(document.documentElement).colorScheme,getComputedStyle(${query('ink')}).color]`),
            `${mode} live=${live} manifest=${manifest} prefers=${preference}`).toEqual([scheme,`rgb(${r}, ${g}, ${b})`]);
        }
        const controlHtml = readFileSync(join(control,'index.html'));
        const html = readFileSync(join(out,'index.html'));
        expect(controlHtml.toString()).not.toContain('button[data-destructive=true]:enabled');
        const rule = html.toString().match(/button\[data-destructive=true\]:enabled[^{]*\{[^}]+\}/g);
        expect(rule).toHaveLength(1);
        console.log('ink bytes', mode, live, manifest ?? 'system',
          sizes(controlHtml), sizes(html), 'rule', sizes(Buffer.from(rule[0])));
      }
    }
  }
}, 120000);

test('an otherwise static page publishes a native reference without script', async () => {
  for (const mode of modes) {
    for (const live of [false,true]) {
      const source = referenceApp('aria-controls', {live});
      const [control, page] = await Promise.all([source.replace('aria-controls="target" ', ''), source]
        .map(async input => readFileSync(join(accepted(await publish(mode,input)),'index.html'))));
      if (!live && mode === 'release') expect(page.toString()).not.toContain('<script');
      expect(page.toString()).toContain('aria-controls="target"');
      console.log('reference bytes', mode, live, sizes(control), sizes(page));
    }
  }
}, 90000);

test('a pane reference refuses conditional, repeated, open and duplicate targets by name', async () => {
  const one = {route:false, alert:false, prefixes:['one']};
  const standard = paneApp(one);
  const conditionalTarget = `component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      button "Close" command="close" commandfor="target"
      if shown:
        dialog id="target"
`;
  const cases = [
    ['target is conditional', conditionalTarget],
    ['target repeats with the same id', paneApp({...one, prefixes:['one','one']})],
    ['id reference is not constant', paneApp({...one, reference:'draft'})],
    ['constant id is declared more than once', standard.replace('      Pane(prefix=("" + "one"))',
      '      Pane(prefix=("" + "one"))\n      text "Duplicate" id="one-confirmation"')],
    ['non-constant id could take the same value', standard.replace('      text draft',
      '      text draft id=draft')],
  ];
  expect(new Set(cases.map(([,source]) => source)).size).toBe(cases.length);
  for (const mode of modes) {
    for (const [reason, source] of cases) {
      const result = await publish(mode, source);
      expect(result.code, mode+' '+reason).toBe(1);
      const messages = result.report.findings.filter(row => row.message.includes(reason));
      expect(messages.length, JSON.stringify(result.report.findings)).toBeGreaterThan(0);
      expect(messages.every(row => row.id === 'web.static-required' && row.message.includes('; '))).toBe(true);
      expect(existsSync(result.out)).toBe(false);
    }
  }
}, 90000);

test('only a document that can mount the button carries its destructive ink', async () => {
  const app = (destructive, reachable = true) => `routes nav:
  home "/" render=build:
    other "/other" render=build
component App:
  view:
    main:
      if ${reachable ? 'top(nav).name == "home"' : 'false'}:
        button "Clear"${destructive ? ' destructive=true' : ''} testId="ink"
      else:
        text "Other"
`;
  const rule = 'button[data-destructive=true]:enabled{';
  await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:'dark'}]});
  const read = (dir, file) => readFileSync(join(dir,file),'utf8');
  const sheets = html => [...html.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map(m=>m[1]);
  for (const mode of modes) {
    const out = accepted(await publish(mode, app(true)));
    const control = accepted(await publish(mode, app(false)));
    expect(read(out,'index.html')).toContain(rule);
    if (mode === 'release') {
      expect(read(out,'other/index.html')).toBe(read(control,'other/index.html'));
    } else {
      // The development route door can mount the other view in this document.
      await open(out, {path:'/other'});
      expect(await evaluate(`!!${query('ink')}`)).toBe(false);
      await evaluate(`[...document.querySelectorAll('body, body *')].find(e=>e.routeCheck).routeCheck.open('/'); true`);
      expect(await evaluate(`${query('ink')}?.getAttribute('data-destructive')`)).toBe('true');
      expect(await evaluate('getComputedStyle('+query('ink')+').color')).toBe('rgb(254, 115, 103)');
    }

    const unreachable = accepted(await publish(mode, app(true, false)));
    const without = accepted(await publish(mode, app(false, false)));
    const untouched = read(unreachable,'other/index.html');
    expect(untouched).not.toContain('data-destructive');
    expect(sheets(untouched)).toEqual(sheets(read(without,'other/index.html')));
  }
}, 90000);

async function systemLinkText() {
  return evaluate(`(() => {
    const probe = document.createElement('span');
    probe.style.color = 'LinkText';
    document.body.append(probe);
    const ink = getComputedStyle(probe).color;
    probe.remove();
    return ink;
  })()`);
}

test('default link text meets WCAG AA on each canvas and honours app colours', async () => {
  const source = `component App:
  view:
    main background-color="Canvas":
      link href="https://example.org/docs":
        text "Read the docs" testId="docs"
`;
  function luminance(rgb) {
    const [r, g, b] = rgb.match(/\d+/g).map(value => {
      const c = Number(value) / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  for (const scheme of ['light', 'dark']) {
    await open(accepted(await publish('release', source, scheme)));
    const [ink, canvas, accent, link] = await evaluate(`(() => {
      const main = document.querySelector('main');
      const colour = () => getComputedStyle(${query('docs')}).color;
      const ink = colour();
      main.style.setProperty('--exact-accent', '#123456');
      const accent = colour();
      main.style.setProperty('--exact-linktext', '#654321');
      return [ink, getComputedStyle(main).backgroundColor, accent, colour()];
    })()`);
    const a = luminance(ink), b = luminance(canvas);
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    expect(ratio, `${scheme} link ${ink} on ${canvas}`).toBeGreaterThanOrEqual(4.5);
    expect(ink).toBe(await systemLinkText());
    expect(accent).toBe('rgb(18, 52, 86)');
    expect(link).toBe('rgb(101, 67, 33)');
  }
});

test('published links follow the nearest Contract accent before and after a press', async () => {
  const source = `component App:
  state flipped = false
  action flip:
    flipped = !flipped
  view:
    main accent-color=(flipped ? "#456789" : "#123456"):
      link href="https://example.org/outer":
        text "Outer"
      column accent-color="#654321":
        link href="https://example.org/inner":
          text "Inner"
        column accent-color="AccentColor":
          link href="https://example.org/inherited":
            text "Inherited"
        link href="https://example.org/named" color="-exact-link":
          text "Named"
        link href="https://example.org/own" color="#224466":
          text "Own"
        column accent-color="auto":
          link href="https://example.org/reset":
            text "Reset"
      button appearance="none" accent-color="#876543":
        link href="https://example.org/tinted":
          text "Tinted"
      button "Flip" press=flip testId="flip"
`;
  const out = accepted(await publish('release', source));
  const colours = () => evaluate(`Object.fromEntries(Array.from(document.links,
    a => [a.textContent, getComputedStyle(a.firstElementChild).color]))`);
  await open(out, {cold:true});
  const expected = {
    Outer:'rgb(18, 52, 86)', Inner:'rgb(101, 67, 33)', Named:'rgb(101, 67, 33)',
    Inherited:'rgb(101, 67, 33)', Own:'rgb(34, 68, 102)',
    Reset:await systemLinkText(), Tinted:'rgb(135, 101, 67)',
  };
  expect(await colours()).toEqual(expected);
  await open(out, {ready:active('flip')});
  expect(await colours()).toEqual(expected);
  await click('flip');
  expect(await colours()).toEqual({...expected, Outer:'rgb(69, 103, 137)'});
});

test('an accent without a role that reads it needs only the control colour', async () => {
  const out = accepted(await publish('release', `component App:
  state on = false
  action flip:
    on = !on
  view:
    main accent-color="#123456":
      button "Flip" press=flip color=(on ? "#456789" : "#654321")
`));
  const html = readFileSync(join(out, 'index.html'), 'utf8');
  expect(html).toContain('accent-color:#123456ff');
  expect(html).not.toContain('--exact-accent');
  expect(html).not.toContain('--exact-link');
});

test('a link role supplied by a theme token follows the control tint', async () => {
  const out = accepted(await publish('release', `theme
  ink = "LinkText"

component App:
  view:
    main:
      button appearance="none" accent-color="#654321":
        link color="ink" href="https://example.org/tint":
          text "Inside"
`));
  await open(out, {cold:true});
  expect(await evaluate('getComputedStyle(document.links[0]).color')).toBe('rgb(101, 67, 33)');
});

test('a link role on hover follows the surrounding accent', async () => {
  const out = accepted(await publish('release', `style Tint:
  color="#213456"
  :hover:
    color="LinkText"

component App:
  view:
    main accent-color="#123456":
      button "Status" appearance="none" style=Tint
`));
  await open(out, {cold:true});
  const point = await evaluate(`(() => {
    const rect = document.querySelector('button').getBoundingClientRect();
    return {x:rect.left + rect.width / 2, y:rect.top + rect.height / 2};
  })()`);
  await send('Input.dispatchMouseEvent', {type:'mouseMoved', ...point});
  expect(await evaluate("getComputedStyle(document.querySelector('button:hover')).color")).toBe('rgb(18, 52, 86)');
});

test('a platform accent named LinkText overrides the outer accent', async () => {
  const out = accepted(await publish('release', `component App:
  view:
    main accent-color="#123456":
      column accent-color="-exact-platform-color(web LinkText, #112233)":
        link href="https://example.org":
          text "Inner"
`));
  await open(out, {cold:true});
  expect(await evaluate('getComputedStyle(document.links[0]).color')).toBe(await systemLinkText());
});

test('a colour choice can start using the link role after a press', async () => {
  const out = accepted(await publish('release', `theme
  ink = "-exact-link"

component App:
  state on = false
  action flip:
    on = !on
  view:
    main accent-color="#123456":
      link color=(on ? "ink" : "#224466") href="https://example.org":
        text "Inside"
      button "Flip" press=flip testId="flip"
`));
  await open(out, {ready:active('flip')});
  const colour = () => evaluate('getComputedStyle(document.links[0]).color');
  expect(await colour()).toBe('rgb(34, 68, 102)');
  await click('flip');
  expect(await colour()).toBe('rgb(18, 52, 86)');
});

for (const [next, expected] of [['ink', 'rgb(18, 52, 86)'], ['#432123', 'rgb(67, 33, 35)']]) {
  test(`a state colour that changes to ${next} selects only the accent it reads`, async () => {
    const out = accepted(await publish('release', `theme
  ink = "LinkText"

component App:
  state colour = "#224466"
  action flip:
    colour = "${next}"
  view:
    main accent-color="#123456":
      link color=colour href="https://example.org":
        text "Inside"
      button "Flip" press=flip testId="flip"
`));
    await open(out, {ready:active('flip')});
    await click('flip');
    expect(await evaluate('getComputedStyle(document.links[0]).color')).toBe(expected);
    if (next !== 'ink') expect(readFileSync(join(out, 'index.html'), 'utf8')).not.toContain('--exact-accent');
  });
}

const staticRoutes = `routes nav:
  home "/" render=build
  other "/other" render=build

`;
for (const [name, body, routes = ''] of [
  ['another route has a link', `if top(nav).name == "other":
        link href=path("home"):
          text "Home"
      else:
        text "No links"`, staticRoutes],
  ['only AccentColor reads it', 'text "Status" color="AccentColor"'],
  ['only a symbol reads it', 'text "Status" color="-exact-symbol"'],
]) {
  test(`an accent adds only accent-color when ${name}`, async () => {
    const page = async accent => accepted(await publish('release', `${routes}component App:
  view:
    main${accent}:
      ${body}
`));
    const html = out => readFileSync(join(out, 'index.html'), 'utf8');
    const control = html(await page(''));
    const out = await page(' accent-color="#123456"');
    expect(html(out)).toBe(control.replace('<main>', '<main style="accent-color:#123456ff;">'));
    if (routes) {
      await open(out, {path:'/other', cold:true});
      expect(await evaluate('getComputedStyle(document.links[0]).color')).toBe('rgb(18, 52, 86)');
    }
  });
}

test('a fixed manifest sets the document scheme before any script runs', async () => {
  const plain = 'component App:\n  view:\n    text "Hi"\n';
  const hover = `style B:
  color="#ffffff"
  :hover:
    color="#ff0000"

component App:
  view:
    view style=B:
      text "Hi"
`;
  for (const mode of modes) {
    for (const [scheme, opposite] of [['dark','light'],['light','dark']]) {
      await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:opposite}]});
      const controls = `component App:
  view:
    column color="light-dark(#000000, #ffffff)":
      input aria-label="Name" testId="field"
      text "Override" color-scheme="${opposite}" testId="override"
`;
      for (const source of [plain, hover, controls]) {
        const out = accepted(await publish(mode, source, scheme));
        expect(readFileSync(join(out, 'index.html'), 'utf8')).toContain(`html{color-scheme:${scheme}}`);
        await open(out);
        expect(await evaluate('getComputedStyle(document.documentElement).colorScheme')).toBe(scheme);
        if (source === controls) {
          expect(await evaluate(`getComputedStyle(${query('field')}).colorScheme`)).toBe(scheme);
          expect(await evaluate(`getComputedStyle(${query('override')}).colorScheme`)).toBe(opposite);
        }
      }
    }
    await open(accepted(await publish(mode, plain)));
    expect(await evaluate('getComputedStyle(document.documentElement).colorScheme')).toBe('normal');
  }
}, 60000);

test('a live width choice wraps at fit-content and expands at max-content', async () => {
  const source = `component App:
  state wrap = true
  action flip:
    wrap = !wrap
  view:
    column width=120:
      view width=(wrap ? "fit-content" : "max-content") testId="label":
        text "A name that wraps across several words"
      button "Toggle" press=flip testId="flip"
`;
  const out = accepted(await publish('release', source));
  await open(out, {ready:active('flip')});
  const width = () => evaluate(`${query('label')}.getBoundingClientRect().width`);
  expect(await width()).toBe(120);
  await click('flip');
  expect(await width()).toBeGreaterThan(120);
  await click('flip');
  expect(await width()).toBe(120);
});

test('Tab returns to the first popover control only while the author opts in', async () => {
  const source = `component App:
  state keep = true
  action reveal:
    showPopover("panel", source="trigger")
  action release:
    keep = false
  view:
    column:
      button "Open" id="trigger" testId="open" press=reveal
      column id="panel" popover="auto" data-ui-focus-cycle=(keep ? some("true") : none):
        button "Hidden" display="none"
        input aria-label="Filter" testId="first" autofocus=true
        button "Release" testId="last" press=release
        button "Disabled" disabled=true
      button "Outside" testId="outside"
`;
  const tab = async (modifiers = 0) => {
    for (const type of ['keyDown', 'keyUp'])
      await send('Input.dispatchKeyEvent', {type, key:'Tab', code:'Tab', windowsVirtualKeyCode:9, modifiers});
    return evaluate('document.activeElement.dataset.testid');
  };
  for (const mode of modes) {
    const ordinary = source.replace('data-ui-focus-cycle=(keep ? some("true") : none)', '');
    const plain = accepted(await publish(mode, ordinary));
    expect(readFileSync(join(plain, 'index.html'), 'utf8')).not.toContain('.uiFocusCycle');
    const out = accepted(await publish(mode, source, undefined, ['ui-focus-cycle']));
    await open(out, {ready:active('open')});
    await click('open');
    expect(await tab(8)).toBe('first');
    expect(await tab()).toBe('last');
    expect(await tab()).toBe('first');
    expect(await tab()).toBe('last');
    await click('last');
    expect(await tab()).toBe('outside');
  }
});
