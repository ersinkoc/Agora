// t-5500 (UI round 10, findings 1 and 6) in a real browser: a chat agent says something, the hub stops, and the window, offline, goes
// to another place and back to Agents. The agent's pane still shows its last conversation (not "Nothing said yet"), the Agents list's
// rows are dimmed as last known, and its filter and grouping tabs keep full strength (their contrast measured). Screenshots of the
// offline Agents place in both themes go to AGORA_SCREENSHOTS (when set). Only agora-fake-agent is used; see browser-harness.mjs.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack, root } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

// The fake agent beside the `agora` the harness runs (AGORA_TEST_BINARY, else AGORA_PERF_BIN), else the repository's debug build.
const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(bin ? join(bin, '..') : join(root, 'target/debug'), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const manifest = `kind = "fake-acp"\ndisplay_name = "fake-acp"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`;

// The contrast of an element's text against what is drawn under it, with every ancestor's opacity applied (WCAG 2 relative luminance).
const contrastOf = (el) => {
  const rgb = (s) => (s.match(/[\d.]+/g) ?? []).map(Number);
  let fg = rgb(getComputedStyle(el).color);
  let opacity = 1;
  for (let at = el; at; at = at.parentElement) opacity *= Number(getComputedStyle(at).opacity);
  let bg;
  for (let at = el; at && !bg; at = at.parentElement) { const c = rgb(getComputedStyle(at).backgroundColor); if (c.length >= 3 && (c[3] ?? 1) > 0.5) bg = c; }
  bg = bg ?? rgb(getComputedStyle(document.body).backgroundColor);
  fg = fg.slice(0, 3).map((v, i) => v * opacity + bg[i] * (1 - opacity));
  const lum = (c) => { const [r, g, b] = c.map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const [a, b] = [lum(fg), lum(bg.slice(0, 3))].sort((x, y) => y - x);
  return { ratio: (a + 0.05) / (b + 0.05), opacity };
};

let stack;
try {
  stack = await startStack();
  const { page, run, home, proj, origin, stopHub } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests/fake-acp.toml'), manifest);
  const agent = run(['agent', 'start', 'fake-acp', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(agent, 'the agent started');
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  await page.waitForSelector('form textarea', { timeout: 30000 });
  await page.fill('form textarea', 'usage');
  await page.click('button:has-text("Send")');
  await page.getByText('counted', { exact: true }).first().waitFor({ timeout: 30000 });

  // The Agents place with the agent's pane open: its row in the list opens it.
  await page.goto(`${origin}/#/`);
  const shell = await shellShown(page);
  assert.ok(shell, 'the window draws the shell');
  await goPlace(page, 'Agents');
  // The place keeps the pane the agent's address opened; a click on its row would fold it, so the row is clicked only when none shows.
  const said = () => page.locator('main[data-place="agents"]').getByText('counted', { exact: true }).first();
  if (!(await said().waitFor({ timeout: 5000 }).then(() => true, () => false))) await page.locator(`[data-agent-row$="/${agent}"]`).first().click();
  await said().waitFor();

  await stopHub();
  await page.locator('.shell[data-link="offline"]').waitFor({ timeout: 60000 });
  // Away and back: the pane is drawn again while nothing can be read.
  await goPlace(page, 'Home');
  await page.locator('.shell-crumb__place', { hasText: 'Home' }).waitFor();
  await goPlace(page, 'Agents');
  await page.locator('[data-offline-card]').waitFor();
  await page.waitForTimeout(1500);
  const main = page.locator('main[data-place="agents"]');
  assert.ok(await main.getByText('counted', { exact: true }).count() > 0, 'the last conversation is kept offline');
  assert.equal(await main.getByText(/Nothing said yet/).count(), 0, 'no "Nothing said yet" under a kept view');
  assert.equal(await main.locator('[data-chat-empty]').count(), 0, 'no empty conversation\'s invitation under a kept view (t-11614)');

  // The window dials again about every second and a half: nothing it shows of the link may blink at a try (t-16926).
  const seen = await page.evaluate(async (id) => {
    const out = new Set();
    for (const end = performance.now() + 6000; performance.now() < end; await new Promise(requestAnimationFrame)) {
      let opacity = 1;
      for (let e = document.querySelector(`[data-agent-row$="/${id}"]`); e; e = e.parentElement) opacity *= Number(getComputedStyle(e).opacity);
      out.add(JSON.stringify({ opacity, chip: document.querySelector('[data-link-state]')?.dataset.linkState, card: !!document.querySelector('[data-offline-card]') }));
    }
    return [...out];
  }, agent);
  assert.deepEqual(seen, [JSON.stringify({ opacity: 0.55, chip: 'offline', card: true })], 'the window looks the same through every try to connect');

  const shots = process.env.AGORA_SCREENSHOTS;
  if (shots) mkdirSync(shots, { recursive: true });
  const engine = process.env.E2E_ENGINE === 'webkit' ? 'webkit' : 'chromium';
  for (const theme of ['dark', 'light']) {
    await page.evaluate((s) => { localStorage.setItem('agora.theme', s); window.dispatchEvent(new StorageEvent('storage', { key: 'agora.theme' })); }, theme);
    await page.emulateMedia({ colorScheme: theme });
    await page.waitForTimeout(600);
    const tabs = await page.locator('.agent-list-head__tabs [role=tab]').evaluateAll((els, f) => els.map((e) => ({ text: e.textContent, ...new Function(`return (${f})`)()(e) })), contrastOf.toString());
    const row = await page.locator(`[data-agent-row$="/${agent}"]`).first().evaluate((e, f) => new Function(`return (${f})`)()(e), contrastOf.toString());
    for (const tab of tabs) assert.ok(tab.ratio >= 4.5 && tab.opacity === 1, `${theme}: the ${tab.text} tab reads ${tab.ratio.toFixed(2)}:1 at opacity ${tab.opacity}`);
    assert.ok(row.opacity < 1, `${theme}: the list's rows are dimmed offline`);
    console.log(`${engine} ${theme}: tabs ${tabs.map((x) => `${x.text} ${x.ratio.toFixed(2)}:1`).join(', ')}; row opacity ${row.opacity.toFixed(2)}`);
    if (shots) await page.screenshot({ path: join(shots, `offline-agents-${engine}-1440-${theme}.png`), animations: 'disabled' });
  }
  console.log('PASS: offline, the conversation is kept across places and the grouping tabs keep full strength');
} finally {
  await stack?.close();
}
