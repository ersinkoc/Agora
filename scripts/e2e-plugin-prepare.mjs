// End-to-end check of a plugin's prepared prompt (`prompt.prepare`, ADR-0114 Amendment B, B5; T82) with a real hub, node and window and
// structured agents (agora-fake-agent --acp), in a real Chromium or WebKit. `scripts/e2e-plugin-actions.mjs` shows `prepare` only refused
// (its demo window has no hub); `pluginDraft.test.tsx` covers the box in jsdom. Here, against agents that really take a prompt:
//
//   - accepted: on a click in its frame the plugin prepares a text for a chat agent; it lands in that agent's box, marked with the
//     plugin's name, and the keyboard is not moved into the box;
//   - held: Send is off, a scripted click on it and Enter send nothing, also once the dwell has passed, until the person puts the
//     keyboard in the box themselves; then the person's Send delivers it exactly once (a second click on Send adds nothing);
//   - read to the end: a text longer than the box shows says how many lines it is and does not go, Send nor Enter, until the person
//     scrolled it to its end;
//   - asked once more: for an agent that acts without asking, the line says so and the person's first Send asks; that question's Send
//     answers nothing within the dwell, and then delivers it exactly once;
//   - readable (t-5282): that agent is on no pane, so the action brings it forward into a new one beside the plugin's, at the default
//     window size; the pane gets a fair share of its row, so a one-line text is read whole without scrolling.
//
// What an agent was sent is counted where it arrives: each fake agent's input is copied to a file before the agent reads it, and a
// delivery is one `session/prompt` holding the text's mark. The plugin says what each call returned on its console.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-plugin-prepare.mjs   (E2E_ENGINE=webkit for WebKit)
//
// AGORA_PERF_BIN names another agora build (agora-fake-agent beside it). Linux and macOS (the agents' input goes through `tee`).
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let failed = 0;
let total = 0;
const check = (ok, what) => { total++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const fake = join(dirname(process.env.AGORA_PERF_BIN ?? process.env.AGORA_TEST_BINARY ?? join(root, 'target/debug/agora')), 'agora-fake-agent');
const DWELL = 600; // ATTENTION_DWELL_MS: Send waits this long after the text arrives, and the question's Send after it appears.

// A chat agent whose input is copied to `log` on its way in; `args` are the fake's own switches.
const acp = (kind, log, args = '') => `kind = "${kind}"\ndisplay_name = "${kind}"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${
  JSON.stringify(['/bin/sh', '-c', `tee -a '${log}' | '${fake}' --acp ${args}`])} }\n`;

// The plugin: each click inside its frame prepares the next text, for the agent of the kind the step names.
const LONG = ['Looks harmless. MARK-B', ...Array.from({ length: 60 }, (_, i) => `line ${i + 1}`), 'Then something else.'].join('\n');
const entry = `
var steps = [['fake-asks', 'Run the tests MARK-A'], ['fake-asks', ${JSON.stringify(LONG)}], ['fake-free', 'Delete the build folder MARK-C']];
var clicks = 0;
addEventListener('click', function () {
  clicks++;
  console.log('agora-e2e-click ' + clicks);
  var step = steps[clicks - 1];
  if (!step) return;
  agora.read('agents.read').then(function (r) {
    var a = r.agents.filter(function (x) { return x.kind === step[0]; })[0];
    if (!a) { console.log('agora-e2e-prep ' + clicks + ' no-agent ' + JSON.stringify(r.agents)); return; }
    agora.prepare(a.id, step[1]).then(function (v) { console.log('agora-e2e-prep ' + clicks + ' ' + (v === null ? 'ok' : 'unexpected ' + JSON.stringify(v))); },
      function (e) { console.log('agora-e2e-prep ' + clicks + ' ' + e.message); });
  });
});
document.body.style.cssText = 'margin:0;height:100vh;background:#123';
`;
const caps = ['agents.read', 'prompt.prepare'];
const manifest = { id: 'preps', name: 'Prompt helper', version: '1.0.0', author: 'e2e', licence: 'MIT', min_agora: '0.1.0', panels: [{ id: 'main', kind: 'global' }], capabilities: caps,
  entry: 'panel.js', files: { 'panel.js': createHash('sha256').update(entry).digest('hex') } };
const bundle = JSON.stringify({ 'agora-plugin-bundle': 1, files: { 'agora-plugin.json': Buffer.from(JSON.stringify(manifest)).toString('base64'), 'panel.js': Buffer.from(entry).toString('base64') } });

let stack;
try {
  stack = await startStack();
  const { page, run, home, work, proj, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  const logs = { asks: join(work, 'asks.in'), free: join(work, 'free.in') };
  writeFileSync(join(home, 'manifests/fake-asks.toml'), acp('fake-asks', logs.asks));
  writeFileSync(join(home, 'manifests/fake-free.toml'), acp('fake-free', logs.free, '--start-bypass'));
  const asks = run(['agent', 'start', 'fake-asks', '--cwd', proj]).match(/agent-\d+/)?.[0];
  run(['agent', 'start', 'fake-free', '--cwd', proj]);
  // How many prompts holding `mark` reached the agent whose input is `log`.
  const delivered = (log, mark) => (existsSync(log) ? readFileSync(log, 'utf8') : '').split('\n')
    .filter((l) => l.includes('"session/prompt"') && l.includes(mark)).length;

  const said = new Map();
  let reached = 0;
  page.on('console', (m) => {
    const p = /^agora-e2e-prep (\d+) (.*)$/.exec(m.text());
    if (p) said.set(Number(p[1]), p[2]);
    const c = /^agora-e2e-click (\d+)$/.exec(m.text());
    if (c) reached = Number(c[1]);
  });
  const heard = async (step, ms = 8000) => {
    for (const end = Date.now() + ms; Date.now() < end; await page.waitForTimeout(50)) if (said.has(step)) return said.get(step);
    return undefined;
  };

  // The plugin beside the asking agent's chat, at the default window size; the free agent is on no pane, so case 3 brings it forward
  // into a new one. Written once as the reloaded page starts (as e2e-plugin-hub.mjs), top frame only.
  await page.waitForFunction(() => /"panel":"agent"/.test(localStorage.getItem('agora.workspace.v1') ?? ''), null, { timeout: 15000 }).catch(() => {});
  const layout = JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'split', direction: 'row', ratios: [0.35, 0.65], children: [
    { type: 'pane', id: 'p1', panel: 'plugin.preps.main' }, { type: 'pane', id: 'p2', panel: 'agent', bind: { agent: `laptop/${asks}` } }] } }, focus: 'p1', touched: true });
  const storage = {
    'agora.plugins.dev.v1': JSON.stringify([{ text: bundle }]),
    'agora.plugins.grants.v1': JSON.stringify({ preps: { version: '1.0.0', seen: caps, granted: caps } }),
    'agora.workspace.v1': layout,
  };
  await page.addInitScript((kv) => {
    try {
      if (window !== window.top || sessionStorage.getItem('e2e.prepare-seeded')) return;
      for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, v);
      sessionStorage.setItem('e2e.prepare-seeded', '1');
    } catch { /* an opaque frame has no storage */ }
  }, storage);
  await page.reload();
  const frame = page.locator('iframe[data-plugin-frame="preps"]').first();
  // When it does not come, the failure says what the pane shows, what this browser kept and what the plugins dialog lists.
  await frame.waitFor({ timeout: 20000 }).catch(async (e) => {
    const pane = (await page.locator('[data-layout-root]').innerText().catch(() => '?')).replace(/\s+/g, ' ').slice(0, 300);
    const kept = await page.evaluate(() => [localStorage.getItem('agora.workspace.v1'), (localStorage.getItem('agora.plugins.dev.v1') ?? 'none').slice(0, 80), localStorage.getItem('agora.plugins.grants.v1')].join(' | '));
    await page.keyboard.press('Control+KeyK'); await page.keyboard.type('Plugins'); await page.keyboard.press('Enter');
    const dialog = await page.locator('[data-plugins-dialog]').innerText({ timeout: 5000 }).catch(() => '?');
    console.log(`the plugins dialog: ${dialog.replace(/\s+/g, ' ').slice(0, 600)}`);
    throw new Error(`${e.message.split('\n')[0]}; at ${page.url()}; the pane: ${pane}; the layout: ${kept}; page errors: ${errors.join('; ') || 'none'}`);
  });
  await page.waitForSelector('form textarea', { timeout: 30000 });
  // The agents are ready for a prompt: each told the window its mode (the free one, that it acts without asking).
  await page.waitForTimeout(1500);

  // A click the plugin's frame gets (an inert frame takes a first click to be in use); sent again if Chromium dropped it
  // (as e2e-plugin-actions.mjs).
  const clickFrame = async () => {
    const want = reached + 1;
    for (let tries = 1; tries <= 3; tries++) {
      const b = await frame.boundingBox();
      const at = [b.x + b.width / 2, b.y + b.height / 2];
      if (await frame.getAttribute('inert') !== null) { await page.mouse.click(...at); await page.waitForTimeout(150); }
      await page.mouse.click(...at);
      for (const end = Date.now() + 1000; Date.now() < end && reached < want; await page.waitForTimeout(25));
      if (reached >= want) return;
      console.log(`(click ${want} did not reach the plugin's frame; sent again)`);
    }
    throw new Error(`click ${want} never reached the plugin's frame`);
  };
  // The chat box that holds the plugin's text: the one of the agent it was prepared for (the action brings that agent forward, maybe
  // into a pane of its own). `pick` finds it once the text is there; the checks then stay on it.
  const forms = page.locator('form:has(textarea)');
  let at = 0;
  const pick = async () => { const n = await forms.count(); for (let i = 0; i < n; i++) if (await forms.nth(i).locator('[data-plugin-draft]').count()) { at = i; return; } };
  const box = () => forms.nth(at).locator('textarea').first();
  const send = () => forms.nth(at).locator('button[type=submit]').first();
  const line = () => forms.nth(at).locator('[data-plugin-draft]').first();
  // A click no person made: the element's own click(), from a script.
  const scriptedSend = () => send().evaluate((b) => b.click());
  // The person comes to the box: a pointer click on it, at its top left so it lands on the text, not on a menu.
  const personInBox = async () => { const b = await box().boundingBox(); await page.mouse.click(b.x + 12, b.y + 8); };
  const shot = async (name) => { if (process.env.SHOT_DIR) await page.screenshot({ path: join(process.env.SHOT_DIR, `prepare-${name}-${process.env.E2E_ENGINE ?? 'chromium'}.png`) }); };

  // 1. Accepted, held, then sent once by the person.
  await clickFrame();
  check(await heard(1) === 'ok', `the plugin's prepare is taken on a click in its frame (${said.get(1)})`);
  await box().waitFor();
  await page.waitForFunction(() => [...document.querySelectorAll('form textarea')].some((t) => t.value === 'Run the tests MARK-A'), null, { timeout: 5000 }).catch(() => {});
  await pick();
  check(await box().inputValue() === 'Run the tests MARK-A', `the text is in the agent's box (${JSON.stringify(await box().inputValue())})`);
  const marked = await line().innerText().catch(() => '');
  check(marked.includes('Prompt helper') && marked.includes('wrote this. Read it before you send it.') && await line().locator('[data-plugin-mark]').count() === 1,
    `the box is marked with the plugin's name (${marked.replace(/\s+/g, ' ')})`);
  check(!(await box().evaluate((b) => b === document.activeElement)), 'the keyboard was not moved into the box');
  check(await send().isDisabled(), 'Send is off');
  await scriptedSend();
  await page.keyboard.press('Enter');
  await page.waitForTimeout(DWELL + 400);
  await scriptedSend();
  await page.keyboard.press('Enter');
  check(await send().isDisabled(), 'after the dwell Send is still off: the person has not come to the box');
  await page.waitForTimeout(1500);
  check(delivered(logs.asks, 'MARK-A') === 0, `a scripted click and Enter sent nothing (${delivered(logs.asks, 'MARK-A')} delivered)`);
  await personInBox();
  await page.waitForTimeout(100);
  check(!(await send().isDisabled()), 'the person comes to the box: Send is on (the dwell since the text came has passed)');
  await send().click();
  await send().click({ force: true, timeout: 2000 }).catch(() => {});
  for (const end = Date.now() + 8000; Date.now() < end && delivered(logs.asks, 'MARK-A') < 1; await page.waitForTimeout(100));
  await page.waitForTimeout(1500);
  check(delivered(logs.asks, 'MARK-A') === 1, `the person's Send delivered it exactly once (${delivered(logs.asks, 'MARK-A')})`);
  check(await box().inputValue() === '' && await page.locator('[data-plugin-draft]').count() === 0, 'the box is empty and the mark gone');

  // 2. A text longer than the box shows: not before the person read it to its end.
  await clickFrame();
  check(await heard(2) === 'ok', `a long text is taken (${said.get(2)})`);
  await page.waitForFunction(() => [...document.querySelectorAll('form textarea')].some((t) => t.value.includes('MARK-B')), null, { timeout: 5000 }).catch(() => {});
  await pick();
  const more = await page.locator('[data-plugin-draft-more]').innerText().catch(() => '');
  check(/62 lines/.test(more), `the line says how long it is (${more.replace(/\s+/g, ' ')})`);
  await personInBox();
  await page.waitForTimeout(DWELL + 150);
  check(await send().isDisabled(), 'after the dwell Send is still off: the text was not read to its end');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(1500);
  check(delivered(logs.asks, 'MARK-B') === 0, `Enter sent nothing (${delivered(logs.asks, 'MARK-B')} delivered)`);
  const b = await box().boundingBox();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  for (let i = 0; i < 40 && await page.locator('[data-plugin-draft-more]').count(); i++) await page.mouse.wheel(0, 400);
  check(await page.locator('[data-plugin-draft-more]').count() === 0 && !(await send().isDisabled()), 'scrolled to its end, Send is on');
  await send().click();
  for (const end = Date.now() + 8000; Date.now() < end && delivered(logs.asks, 'MARK-B') < 1; await page.waitForTimeout(100));
  await page.waitForTimeout(1000);
  check(delivered(logs.asks, 'MARK-B') === 1, `then it is delivered exactly once (${delivered(logs.asks, 'MARK-B')})`);

  // 3. An agent that acts without asking: one more question, its Send held for the dwell.
  await clickFrame();
  check(await heard(3) === 'ok', `a text for the agent that acts without asking is taken (${said.get(3)})`);
  await page.waitForFunction(() => [...document.querySelectorAll('form textarea')].some((t) => t.value === 'Delete the build folder MARK-C'), null, { timeout: 8000 }).catch(() => {});
  await pick();
  // t-5282: the new pane has a fair share of its row, a third of three, and its one-line text reads whole. Split right gave it half of
  // the plugin's pane: at this window a box under 50 px wide, where the text wrapped out of sight and had to be scrolled (the
  // read-to-end hold) before it could go.
  const width = await box().evaluate((t) => t.clientWidth);
  const share = await box().evaluate((t) => {
    const own = t.closest('[data-pane]');
    const all = [...document.querySelectorAll('[data-pane]')].map((p) => p.getBoundingClientRect().width);
    return own ? own.getBoundingClientRect().width / all.reduce((a, b) => a + b, 0) : 0;
  });
  const panes = await page.locator('[data-pane]').count();
  const asked = await forms.nth(at).locator('[data-plugin-draft-more]').count();
  check(panes === 3 && share > 0.3 && asked === 0,
    `the agent brought forward has a fair share of its row and reads its text whole (${panes} panes, ${Math.round(share * 100)}% of the row, box ${width} px, ${asked ? 'scrolling asked' : 'no scrolling asked'})`);
  // The dwell from when the text came: the person in the box at once still finds Send off.
  await personInBox();
  check(await send().isDisabled(), 'the person in the box at once: Send is off for the dwell since the text came');
  await shot('risky');
  const risky = forms.nth(at).locator('[data-plugin-draft][data-risky]').first();
  const riskyText = await risky.innerText().catch(() => '');
  check(riskyText.includes('acts without asking'), `the line says the agent acts without asking (${riskyText.replace(/\s+/g, ' ')})`);
  check(await box().inputValue() === 'Delete the build folder MARK-C', `the box shown is that agent's (${JSON.stringify(await box().inputValue())})`);
  await page.waitForTimeout(DWELL + 150);
  check(!(await send().isDisabled()), 'and then is on');
  await send().click();
  const ask = forms.nth(at).locator('[data-plugin-draft-ask]').first();
  await ask.waitFor({ timeout: 3000 }).catch(() => {});
  check(await ask.getAttribute('role') === 'alertdialog' && (await ask.innerText()).includes('Send text a plugin wrote to an agent that acts without asking?'),
    `the first Send asks once more (${(await ask.innerText().catch(() => '')).replace(/\s+/g, ' ')})`);
  const yes = ask.locator('[data-plugin-draft-yes]');
  await yes.click({ force: true, timeout: 1000 }).catch(() => {});
  await page.waitForTimeout(300);
  check(delivered(logs.free, 'MARK-C') === 0, `the question's Send within the dwell sent nothing (${delivered(logs.free, 'MARK-C')} delivered)`);
  await page.waitForTimeout(DWELL);
  await yes.click();
  for (const end = Date.now() + 8000; Date.now() < end && delivered(logs.free, 'MARK-C') < 1; await page.waitForTimeout(100));
  await page.waitForTimeout(1500);
  check(delivered(logs.free, 'MARK-C') === 1, `then it is delivered exactly once (${delivered(logs.free, 'MARK-C')})`);
  check(delivered(logs.asks, 'MARK-C') === 0, 'and to that agent only');
  check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
} catch (e) {
  check(false, `the run went through: ${e.message.split('\n')[0]}`);
} finally {
  await stack?.close();
}
console.log(`\n${total - failed}/${total} passed in ${process.env.E2E_ENGINE ?? 'chromium'}`);
process.exit(failed ? 1 : 0);
