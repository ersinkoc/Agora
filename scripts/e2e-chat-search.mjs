// t-16198: search in a conversation, in place, against the real server: the count, the marks laid over the text, previous and next, one
// page of older messages per press and none without one, the keyboard, a phone's width, and that the log is not drawn again for typing.
// Run against the disposable stack in browser-harness.mjs, never a remote hub. SHOTS=<dir> keeps pictures in both themes.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert.ok(!process.env.AGORA_REMOTE_ORIGIN, 'chat search requires a throw-away local hub');
const turns = 36;
const name = (n) => 'turn-' + String(n).padStart(2, '0') + '.';
// The fake agent answers with the prompt itself, so every word is there twice: in the question and in the answer.
const body = (n) => `${name(n)} The **needle**\`s\` thread${n === 1 ? ' with a cobweb' : ''}\n\n` + 'page fixture data '.repeat(450);
const ok = (what) => console.log('ok  ' + what);
let stack;
try {
  stack = await startStack();
  const { page, run, home, bin, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent' + (process.platform === 'win32' ? '.exe' : ''));
  writeFileSync(join(home, 'manifests', 'fake-search.toml'), 'kind = "fake-search"\ndisplay_name = "Fake search agent"\nversion = "1"\nmin_engine = 1\n'
    + '[structured]\nacp = { argv = ' + JSON.stringify([fake, '--acp']) + ' }\n');
  const id = /agent-\d+/.exec(run(['agent', 'start', 'fake-search', '--cwd', proj]))?.[0];
  assert.ok(id);
  await page.goto(origin + '/#/agent/' + encodeURIComponent('laptop/' + id));
  await page.reload();
  const log = page.getByRole('log');
  const entries = log.locator('[data-line]');
  const composer = page.locator('form textarea');
  const open = page.locator('[data-chat-search-open]');
  const bar = page.locator('[data-chat-search]');
  const field = bar.locator('input');
  const count = bar.locator('[data-chat-search-count]');
  const says = (text) => page.waitForFunction((t) => document.querySelector('[data-chat-search-count]')?.textContent === t, text, { timeout: 5000 }).catch(async () => assert.equal(await count.textContent(), text));
  await composer.waitFor();
  assert.equal(await open.count(), 0, 'an empty conversation offers no search');
  for (let n = 1; n <= turns; n++) {
    await composer.fill(body(n));
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await entries.filter({ hasText: name(n) }).nth(1).waitFor();
  }
  await page.reload();
  await entries.filter({ hasText: name(turns) }).nth(1).waitFor();
  const drawn = await entries.count();
  assert.ok(drawn < turns * 2, 'the oldest turns are not loaded');

  await open.click();
  assert.ok(await field.evaluate((e) => e === document.activeElement), 'the field has the keyboard');
  await page.evaluate(() => {
    window.logChanges = 0;
    new MutationObserver((all) => { window.logChanges += all.filter((m) => m.type === 'childList' || m.type === 'characterData').length; })
      .observe(document.querySelector('[role=log]'), { childList: true, subtree: true, characterData: true });
  });
  await field.pressSequentially('NEEDLE');
  await says(`${drawn} / ${drawn}`);
  await page.waitForTimeout(400); // past the rest after which a search goes to its match
  assert.equal(await page.evaluate(() => window.logChanges), 0, 'typing draws nothing in the log again');
  assert.equal(await entries.count(), drawn, 'typing loads nothing');
  ok(`typing counts the ${drawn} matching messages and leaves the log as it is`);

  const marks = () => page.evaluate(() => {
    if (!CSS.highlights) return undefined;
    const words = (n) => [...(CSS.highlights.get(n) ?? [])].map((r) => r.toString());
    return { all: words('chat-find'), now: words('chat-find-now'), at: [...(CSS.highlights.get('chat-find-now') ?? [])][0]?.startContainer.parentElement.closest('[data-line]').dataset.line };
  });
  const now = () => page.evaluate(() => {
    const r = [...(CSS.highlights?.get('chat-find-now') ?? [])][0] ?? document.querySelector('[data-found]');
    const b = r?.getBoundingClientRect(), l = document.querySelector('[role=log]').getBoundingClientRect();
    return b && b.top >= l.top && b.top < l.bottom;
  });
  const first = await marks();
  if (first) {
    assert.equal(first.all.length, drawn);
    assert.deepEqual([...new Set(first.all)], ['needle']);
    assert.deepEqual(first.now, ['needle']);
    ok('every match is marked, the current one apart');
  } else ok('this browser marks nothing: the current message has a frame');
  assert.ok(await now(), 'the current match is in sight');
  // In an answer the word is half bold and half code; the question is drawn as it was typed, so it does not read "needles".
  await field.fill('needles');
  await says(`${drawn / 2} / ${drawn / 2}`);
  await page.waitForTimeout(400);
  if (first) assert.deepEqual([...new Set((await marks()).all)], ['needles'], 'a word half bold, half code is one mark');
  ok('an answer is found by its words as they read, across formatting');
  await field.fill('needle');
  await says(`${drawn} / ${drawn}`);
  const ids = await entries.evaluateAll((all) => all.map((e) => e.dataset.line));
  const current = async () => (await marks())?.at ?? await page.locator('[data-found]').getAttribute('data-line');
  await field.press('Enter');
  await says(`1 / ${drawn}`);
  assert.equal(await current(), ids[0], 'next after the newest goes round to the oldest');
  await page.waitForFunction(() => document.querySelector('[role=log]').scrollTop < 2000);
  assert.ok(await now(), 'the first match was brought into sight');
  await field.press('Shift+Enter');
  await says(`${drawn} / ${drawn}`);
  await bar.getByRole('button', { name: 'Previous match' }).click();
  await says(`${drawn - 1} / ${drawn}`);
  assert.ok(await now());
  ok('Enter, Shift+Enter and the arrows go through the matches, round at both ends');
  if (process.env.SHOTS) for (const theme of ['dark', 'light']) {
    await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
    await page.waitForTimeout(500); // the colours change over a moment
    await page.screenshot({ path: join(process.env.SHOTS, `chat-search-${theme}.png`) });
  }

  await field.fill('cobweb');
  await says('No matching messages');
  const older = bar.locator('[data-chat-search-older]');
  let pages = 0;
  while (await count.textContent() === 'No matching messages') {
    assert.ok(++pages <= 6, 'the search reaches the start');
    const before = await entries.count();
    await older.click();
    await page.waitForFunction((n) => document.querySelectorAll('[role=log] [data-line]').length > n, before);
    const loaded = await entries.count();
    await page.waitForTimeout(500);
    assert.equal(await entries.count(), loaded, 'one press reads one page');
  }
  await says('2 / 2');
  ok(`"Search older messages" read ${pages} page(s), one a press, until the match was there`);
  await field.press('Shift+Enter');
  await says('1 / 2');
  await page.waitForFunction(() => document.querySelector('[role=log]').scrollTop < 2000);
  assert.ok(await now());

  await field.press('Escape');
  await bar.waitFor({ state: 'detached' });
  assert.ok(await open.evaluate((e) => e === document.activeElement), 'closing gives the keyboard back to the button');
  assert.equal(await page.evaluate(() => (CSS.highlights?.size ?? 0) + document.querySelectorAll('[data-found]').length), 0, 'no mark stays');
  ok('Escape closes it, gives the keyboard back and leaves no mark');

  // Code longer and wider than its box: the match comes into sight inside that box too, and nothing but the box and the log moves.
  await composer.fill(['A long block', '```', 'x'.repeat(300) + ' farword', ...Array.from({ length: 60 }, (_, i) => 'line ' + i), 'deepword', '```'].join('\n'));
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await log.locator('[data-code-block]').filter({ hasText: 'deepword' }).waitFor();
  await open.click();
  for (const word of ['deepword', 'farword']) {
    await field.fill(word);
    await says('2 / 2');
    await page.waitForTimeout(400);
    const seen = await page.evaluate((w) => {
      const box = [...document.querySelectorAll('[data-scroll-box]')].find((b) => b.textContent.includes(w));
      const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
      const r = document.createRange();
      for (let n = walk.nextNode(); n; n = walk.nextNode()) { const at = n.data.indexOf(w); if (at >= 0) { r.setStart(n, at); r.setEnd(n, at + w.length); break; } }
      const p = r.getBoundingClientRect(), b = box.getBoundingClientRect(), l = document.querySelector('[role=log]').getBoundingClientRect();
      const inside = (o) => p.width > 0 && p.top >= o.top && p.bottom <= o.bottom && p.left >= o.left && p.right <= o.right;
      return { box: inside(b), log: inside(l), page: scrollY + document.documentElement.scrollLeft, at: [box.scrollLeft, box.scrollTop] };
    }, word);
    assert.ok(seen.box && seen.log && seen.page === 0, `${word} is cut off: ${JSON.stringify(seen)}`);
    if (word === 'deepword') assert.ok(seen.at[1] > 0); else assert.ok(seen.at[0] > 0 && seen.at[1] < 40);
  }
  ok('a match at the end of a long code block, and one far to the right, come into sight in the block too');
  await field.press('Escape');

  // The phone has no bar over a conversation: its search is in the agent's menu.
  await page.setViewportSize({ width: 390, height: 844 });
  await composer.waitFor();
  assert.equal(await open.count(), 0);
  await page.getByRole('button', { name: /^Actions for / }).first().click();
  await page.getByRole('menuitem', { name: 'Search this conversation', exact: true }).click();
  await page.waitForFunction(() => document.activeElement?.closest('[data-chat-search]'));
  await field.fill('needle');
  await page.waitForFunction(() => /^\d+ \/ \d+$/.test(document.querySelector('[data-chat-search-count]').textContent));
  await page.waitForTimeout(400);
  assert.ok(await now(), 'the match is in sight');
  assert.ok(await bar.evaluate((e) => e.scrollWidth <= e.clientWidth && document.documentElement.scrollWidth <= innerWidth), 'the search fits a phone');
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, 'chat-search-390.png') });
  await bar.getByRole('button', { name: 'Close the search' }).click();
  await bar.waitFor({ state: 'detached' });
  ok('on a phone it opens from the menu, fits and closes');
  assert.deepEqual(stack.errors, []);
  console.log('PASS');
} finally {
  await stack?.close();
}
