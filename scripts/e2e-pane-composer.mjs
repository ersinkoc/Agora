// A chat's message box stays inside its pane. Six agent panes (three fake chats, three shells, two rows of three) in a 1200 x 800 window:
// each chat pane is about 330 px tall, and its header, the Agent address card and the message box with its Enter hint once took more
// than that, so the box drew over the pane below and the chat log got no room. Every pane must keep what it draws inside itself (the
// point under the box is the pane's own), and the chat log must keep room for two lines of its own text, whatever the fonts (CI's are
// not a Mac's). No real agent or account: `agora-fake-agent --adapter` and `sh`.
// Needs the browser-harness prerequisites; E2E_ENGINE=webkit runs it in WebKit. AGORA_SCREENSHOTS=<dir> also saves the window in both themes.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
try {
  stack = await startStack({ viewport: { width: 1200, height: 800 } });
  const { page, run, proj, errors } = stack;
  const started = (kind) => {
    const local = run(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert.ok(local, `a ${kind} agent started`);
    return `laptop/${local}`;
  };
  const chats = [started('fake-adapter'), started('fake-adapter'), started('fake-adapter')];
  const shells = [started('shell'), started('shell'), started('shell')];
  // Two rows of three: a chat above a shell in each column, as a person who splits the window into six would have it.
  const pane = (agent, n) => ({ type: 'pane', id: `p${n}`, panel: 'agent', bind: { agent } });
  const row = (agents, from) => ({ type: 'split', direction: 'row', ratios: [1 / 3, 1 / 3, 1 / 3], children: agents.map((a, i) => pane(a, from + i)) });
  const layout = { type: 'split', direction: 'column', ratios: [0.5, 0.5], children: [row(chats, 0), row(shells, 3)] };
  // Written as the reloaded page starts, before the window reads it: the page open now fills its empty pane with the first shell it
  // sees and saves that, which on a slow runner comes after a write made from here (CI 47543239883: one pane, laptop/agent-4).
  await page.context().addInitScript((v) => localStorage.setItem('agora.workspace.v1', v), JSON.stringify({ version: 1, layout: { version: 1, root: layout }, focus: 'p0', touched: true }));
  await page.reload();
  await page.waitForFunction((n) => document.querySelectorAll('[data-pane] form textarea').length >= n, chats.length, { timeout: 30000 })
    .catch(async (e) => { throw new Error(`the chat panes did not open: ${await page.locator('main').innerText().catch(() => '(none)')}; ${e.message.split('\n')[0]}`); });
  await page.waitForFunction((n) => document.querySelectorAll('[data-pane][data-agent]').length >= n, 6, { timeout: 30000 });
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

  const measure = () => page.evaluate(() => [...document.querySelectorAll('[data-pane][data-agent]')].filter((p) => p.querySelector('form textarea')).map((p) => {
    const pr = p.getBoundingClientRect();
    const f = p.querySelector('form').getBoundingClientRect();
    const logEl = p.querySelector('[role=log]');
    const log = logEl?.getBoundingClientRect();
    // The log's room for text: its height less its own padding, in lines of its own text (font-independent: CI's fonts are not these).
    const cs = logEl && getComputedStyle(logEl);
    const line = cs ? (parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.5) : 0;
    const room = cs ? log.height - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom) : -1;
    // What a click on the box's lower edge reaches: the pane's own box, or whatever lies there (the pane below).
    const hit = document.elementFromPoint(f.left + 8, Math.min(f.bottom - 2, innerHeight - 1));
    return {
      agent: p.dataset.agent, pane: [Math.round(pr.width), Math.round(pr.height)], form: [Math.round(f.top - pr.top), Math.round(f.bottom - pr.top)],
      below: Math.round(f.bottom - pr.bottom), own: !!hit && p.contains(hit), log: log ? Math.round(log.height) : -1,
      lines: line > 0 ? Math.round((room / line) * 10) / 10 : -1,
      address: !!p.querySelector('[data-agent-address]') && getComputedStyle(p.querySelector('[data-agent-address]')).display !== 'none',
    };
  }));
  const shown = await measure();
  console.log(JSON.stringify(shown));
  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    // Before the checks, so a failing run shows what it measured.
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.screenshot({ path: join(screenshots, `pane-composer-six-${theme}.png`), animations: 'disabled' });
    }
  }
  assert.equal(shown.length, chats.length, 'every chat pane has its message box');
  for (const s of shown) {
    assert.ok(s.below <= 0, `${s.agent}: the message box ends ${s.below} px below its pane (${JSON.stringify(s)})`);
    assert.ok(s.own, `${s.agent}: the point under the message box belongs to another pane (${JSON.stringify(s)})`);
    assert.ok(s.lines >= 2, `${s.agent}: the chat log keeps room for two lines of its text, not ${s.lines} (${JSON.stringify(s)})`);
    assert.ok(!s.address, `${s.agent}: a pane has no Agent address row (t-4239: it is copied from the pane's ⋯) (${JSON.stringify(s)})`);
  }

  // A tall pane too: the same six panes in a 1200 x 1600 window keep their message box in their pane, and no address row (t-4239).
  await page.setViewportSize({ width: 1200, height: 1600 });
  await page.waitForFunction(() => innerHeight === 1600);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const tall = await measure();
  for (const s of tall) assert.ok(!s.address && s.below <= 0, `${s.agent}: a tall pane has no address row and keeps its message box (${JSON.stringify(s)})`);

  assert.deepEqual(errors, []);
  console.log('PASS: with six panes in a 1200 x 800 window every chat keeps its message box inside its pane, and its log some room.');
} finally {
  await stack?.close();
}
