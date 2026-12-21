import assert from "node:assert/strict";

export function watchAlarms() {
  let next = 1;
  const ids = new WeakMap();
  const id = el => {
    if (!ids.has(el)) ids.set(el, next++);
    return ids.get(el);
  };
  const field = name => document.querySelector('[data-testid="'+name+'"]')?.textContent;
  window.alarmsOverTime = [];
  let last;
  new MutationObserver(() => {
    const labels = Array.from(document.querySelectorAll('[data-testid="alarm"]'), id);
    const sample = { labels, rings: field("rings"), status: field("status") };
    const key = JSON.stringify(sample);
    if (key === last) return;
    window.alarmsOverTime.push({ ms: performance.now(), ...sample });
    last = key;
  }).observe(document, { childList: true, characterData: true, subtree: true });
}

export function countAlarms(labels, rings, status) {
  return async (page, mark) => {
    await page.getByTestId("status").filter({ hasText: status }).waitFor({ timeout: 20_000 });
    const sample = await page.getByTestId("alarm").evaluateAll(els => ({
      cards: els.map(el => {
        const {x, y, width, height, bottom} = el.getBoundingClientRect();
        const visible = el.checkVisibility({checkOpacity:true, checkVisibilityCSS:true});
        return { text: el.innerText, x, y, width, height, bottom, visible };
      }),
      timeline: window.alarmsOverTime ?? null
    }));
    sample.heard = await page.getByTestId("rings").innerText();
    sample.status = await page.getByTestId("status").innerText();
    await mark(rings === 0 ? "as-published" : "done", sample, true);
    const { cards } = sample;
    assert.deepEqual(cards.map(c => c.text), Array(labels).fill("Alarm"));
    assert(cards.every(c => c.visible && c.width > 0 && c.height > 0));
    assert(cards.every((c,i) => !i || c.y >= cards[i-1].bottom));
    assert.equal(sample.heard, String(rings));
    assert.equal(sample.status, status);
    if (rings) {
      const [last] = sample.timeline.slice(-1);
      assert.equal(last.rings, sample.heard);
      assert.equal(last.status, "Done");
      assert.equal(last.labels.length, new Set(last.labels).size);
      assert.equal(last.labels.length, cards.length);
    } else {
      assert.equal(sample.timeline, null);
    }
  };
}
