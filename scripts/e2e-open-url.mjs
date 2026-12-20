// ADR-0196 (B, C, step 3b): a plain Shell with no hooks asks to open its local server through BROWSER and a sign-in through the
// platform opener. The node and hub are disposable. The window shows both offers in a real browser. The line names the
// newest address with "and one more address", never its query; Open asks the machine for the full address and opens it in a new tab
// with no opener, and the line goes on to the loopback one, which offers Preview and brings the Preview pane; Dismiss hides the line
// in this window. Neither the hub's log nor its files keep the address's query.
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-open-url.mjs
// See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves the line in both themes, wide and on a phone.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';
import { checkA11y, startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('SKIP: the agent here is a POSIX shell script.');
  process.exit(0);
}

const SECRET = 'QSECRET7';
// A sign-in that waits for its callback on the agent's machine: the line adds the hint to use a code instead.
const SIGN_IN = `https://auth.example.com/authorize?client_id=agora&redirect_uri=http%3A%2F%2F127.0.0.1%3A8765%2Fcb&state=${SECRET}`;
const freePort = () => new Promise((resolve) => {
  const probe = createServer();
  probe.listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const port = await freePort();
const LOOPBACK = `http://127.0.0.1:${port}/`;
/** Every file under `dir` that holds `text` (the hub's database and logs are bytes: a plain search is enough). */
const holding = (dir, text) => {
  const found = [];
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      const s = statSync(p);
      if (s.isDirectory()) walk(p);
      else if (s.isFile() && readFileSync(p).includes(text)) found.push(p);
    }
  };
  walk(dir);
  return found;
};

let stack;
let logDir;
try {
  // The hub's and the node's output always go to a folder, which the end reads for the address.
  logDir = process.env.AGORA_E2E_LOGS ?? mkdtempSync(join(tmpdir(), 'agt-ou-'));
  mkdirSync(logDir, { recursive: true });
  const bin = process.env.AGORA_TEST_BINARY ?? join(import.meta.dirname, '..', 'target/debug/agora');
  // The agent starts a web server (so its pane also says "Started a server", t-10944), offers its own loopback address, then the
  // sign-in: the line names the newest. The agent then waits, as a CLI waits for its sign-in.
  const serve = `require('node:http').createServer((q, s) => s.end('dev')).listen(${port}, '127.0.0.1')`;
  const opener = process.platform === 'darwin' ? 'open' : 'xdg-open';
  // Never run a real system browser if the node failed to install its private launcher.
  const guard = `case "$BROWSER" in */bin/agora-browser) ;; *) exit 1 ;; esac; [ "$(command -v ${opener})" = "\${BROWSER%/*}/openers/${opener}" ] || exit 1`;
  const script = `${guard}; '${process.execPath}' -e "${serve}" & sleep 2; "$BROWSER" '${LOOPBACK}'; "${opener}" '${SIGN_IN}'; echo offered:$?; sleep 600`;
  stack = await startStack({ binary: bin, shellLaunch: ['sh', '-c', script], logDir });
  const { page, errors, start } = stack;
  page.setDefaultTimeout(20_000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `open-url-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: 'dark' });
  };
  // Nothing leaves this machine: the sign-in's page is answered here.
  await page.context().route('https://auth.example.com/**', (r) => r.fulfill({ contentType: 'text/html', body: '<!doctype html><title>sign in</title><h1>sign in</h1>' }));

  await start('Shell');
  const agentUrl = page.url();
  const line = page.locator('[data-open-url-offer]');
  // The loopback offer can render before the sign-in reaches the pane.
  await line.filter({ hasText: 'auth.example.com/authorize and one more address' }).waitFor({ timeout: 45_000 });
  const said = await line.innerText();
  assert.match(said, /wants to open auth\.example\.com\/authorize and one more address/);
  assert.match(said, /sign in with a code/);
  assert.ok(!said.includes(SECRET) && !said.includes('client_id'), `the line never shows the query: ${said}`);
  assert.equal(await page.locator('iframe').count(), 0, 'the line opens nothing by itself');
  console.log(`ok   the agent's pane offers the newest address: "${said.replace(/\s+/g, ' ')}"`);
  // The node notices the agent's server too (every 5 s): its "Started a server" line sits above, the two read as one header block.
  await page.locator('[data-preview-notice]').waitFor({ timeout: 45_000 });
  await shoot('both');
  // A narrow pane (a desktop window of 720 px: the pane is about 450 px beside the list), where the hint wraps.
  await page.setViewportSize({ width: 720, height: 900 });
  await shoot('both-narrow');
  await page.setViewportSize({ width: 1440, height: 900 });
  // In Turkish, switched live (the offers are not in a snapshot, so the page is not loaded again).
  const language = (l) => page.evaluate((v) => { localStorage.setItem('ui.language', v); window.dispatchEvent(new StorageEvent('storage', { key: 'ui.language' })); }, l);
  await language('tr');
  await page.waitForFunction(() => /açmak istiyor/.test(document.querySelector('[data-open-url-offer]')?.textContent ?? ''));
  await shoot('both-tr');
  await language('en');
  await page.waitForFunction(() => /wants to open/.test(document.querySelector('[data-open-url-offer]')?.textContent ?? ''));
  await checkA11y(page, { include: '[data-open-url-offer]', label: "the agent's open line", themes: ['dark', 'light'] });

  // More ⋯ (t-11453): away from the agent (in Settings), the top bar's More has a dot for the address the agent asked to open, and lists the agent;
  // opening More is seeing it, so the dot goes out while the row stays. The row brings the agent, whose line has Open; it opens nothing.
  const moreNew = page.locator('button[aria-haspopup=menu]:has([data-open-new])');
  const moreMenu = async () => { await page.getByRole('button', { name: /^More/ }).and(page.locator('[aria-haspopup=menu]')).first().click(); };
  const signInRow = page.getByRole('menuitem', { name: /wants to open auth\.example\.com$/ });
  await page.goto(`${stack.origin}/#/settings`);
  await moreNew.waitFor();
  // The loopback offer's server is still a new suggestion of Preview: both are new, said as one name.
  assert.equal(await moreNew.getAttribute('aria-label'), 'More, 2 new');
  await shoot('more-dot');
  await moreNew.click();
  await signInRow.waitFor();
  // The row is the agent's name and its host; the whole sentence is its title and name.
  assert.match((await signInRow.innerText()).replace(/\s+/g, ' '), /^shell · \S+ auth\.example\.com$/);
  assert.equal(await signInRow.getAttribute('title'), await signInRow.getAttribute('aria-label'), 'the row has its sentence whole in its title');
  assert.equal(await page.getByRole('menuitem', { name: /127\.0\.0\.1/ }).count(), 0, "a loopback offer is Preview's, not a row");
  await shoot('more-menu');
  await language('tr');
  await page.getByRole('menuitem', { name: /auth\.example\.com adresini açmak istiyor$/ }).waitFor();
  await shoot('more-menu-tr');
  await language('en');
  await signInRow.waitFor();
  await page.keyboard.press('Escape');
  await signInRow.waitFor({ state: 'detached' });
  assert.equal(await page.locator('[data-open-new]').count(), 0, 'listed once, the offer is no longer new');
  await moreMenu();
  await signInRow.click();
  await line.waitFor();
  console.log('ok   More says a new offer of an agent not on screen, lists it, and its row brings the agent');

  // Open: the machine gives the full address, and it opens in a new tab that cannot reach this window.
  const [tab] = await Promise.all([page.context().waitForEvent('page'), line.getByRole('button', { name: 'Open', exact: true }).click()]);
  await tab.waitForLoadState('domcontentloaded');
  assert.equal(tab.url(), SIGN_IN);
  assert.equal(await tab.evaluate(() => window.opener), null, 'opened with no opener');
  await tab.close();
  console.log('ok   Open opens the full address in a new tab, with no opener');

  // Opened, the line goes on to the agent's other offer: its machine's own loopback. While the "Started a server" line above names the
  // same port, that line's Preview is the one way in: the open line has no button of its own (one Preview per port).
  await page.waitForFunction((p) => new RegExp(`wants to open 127\\.0\\.0\\.1:${p}`).test(document.querySelector('[data-open-url-offer]')?.textContent ?? ''), port);
  assert.doesNotMatch(await line.innerText(), /more address/);
  assert.equal(await line.getByRole('button', { name: /^(Preview|Open)$/ }).count(), 0, 'one Preview per port: the server line has it');
  await shoot('loopback-before');
  await page.setViewportSize({ width: 390, height: 844 });
  await line.waitFor();
  await shoot('loopback-phone');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.locator('[data-preview-notice]').getByRole('button', { name: 'Preview', exact: true }).click();
  await page.locator('.preview-pane').first().waitFor();
  assert.equal(await page.locator('iframe').count(), 0, 'Preview brings the pane; nothing opens by itself');
  // Back to the agent (the address's hash alone changes: the page is not loaded again, so the window still has the offer). The pane
  // showed the server, so its line has gone, and the open line offers Preview itself.
  await page.goto(agentUrl);
  await line.waitFor();
  await page.locator('[data-preview-notice]').waitFor({ state: 'detached' });
  await line.getByRole('button', { name: 'Preview', exact: true }).waitFor();
  await shoot('loopback-after');
  await line.getByRole('button', { name: 'Preview', exact: true }).click();
  await page.locator('.preview-pane').first().waitFor();
  assert.equal(await page.locator('iframe').count(), 0, 'Preview brings the pane; nothing opens by itself');
  console.log("ok   an offer of the machine's own loopback has one Preview per port, which brings the Preview pane");
  await page.goto(agentUrl);
  await line.waitFor();
  await line.getByRole('button', { name: `Dismiss the offer to open 127.0.0.1:${port}`, exact: true }).click();
  await line.waitFor({ state: 'detached' });
  console.log('ok   Dismiss hides the line');

  // Four agents asking at once (t-11453): More lists the newest three and counts the rest on the last row.
  for (let i = 0; i < 4; i++) {
    await start('Shell');
    await line.filter({ hasText: 'auth.example.com/authorize' }).waitFor({ timeout: 45_000 });
  }
  await page.goto(`${stack.origin}/#/settings`);
  await moreNew.waitFor();
  await moreNew.click();
  const rows = page.getByRole('menuitem', { name: /wants to open auth\.example\.com/ });
  await page.waitForFunction(() => document.querySelectorAll('[role=menuitem][title]').length === 3);
  assert.equal(await rows.count(), 3, 'at most three agents');
  await page.getByRole('menuitem', { name: '1 more agent wants to open an address', exact: true }).waitFor();
  await shoot('more-four');
  await language('tr');
  await page.waitForFunction(() => /1 ajan daha bir adres açmak istiyor/.test(document.querySelector('[role=menu]')?.textContent ?? ''));
  await shoot('more-four-tr');
  await language('en');
  // The count's row opens the Agents place.
  await page.getByRole('menuitem', { name: '1 more agent wants to open an address', exact: true }).click();
  await page.waitForFunction(() => /^#\/agents/.test(window.location.hash));
  console.log('ok   with four agents asking, More lists three and a row counting the fourth, which opens Agents');

  // The phone (t-11886): its More says what the window's says. The phone counts what its own More listed, so its ⋯ has the dot; More
  // lists three agents and a row counting the fourth; seeing More puts the dot out while the rows stay; a row brings the agent.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${stack.origin}/#/`);
  await page.locator('.phone').first().waitFor();
  const phoneMore = page.locator('[data-phone-more-link]').first();
  await page.locator('[data-phone-more-link] [data-open-new]').first().waitFor();
  assert.match(await phoneMore.getAttribute('aria-label'), /^More, (an agent wants to open an address|2 new)$/);
  await shoot('phone-more-dot');
  await page.setViewportSize({ width: 320, height: 640 });
  await shoot('phone-more-dot-320');
  await page.setViewportSize({ width: 390, height: 844 });
  await phoneMore.click();
  const phoneRows = page.locator('[data-phone-more-offers] [data-more-offer]');
  await page.waitForFunction(() => document.querySelectorAll('[data-phone-more-offers] [data-more-offer]').length === 3);
  await page.locator('[data-phone-more-offers] [data-more-offers-rest]').filter({ hasText: '1 more agent wants to open an address' }).waitFor();
  assert.match(await phoneRows.first().getAttribute('aria-label'), /^shell · \S+ wants to open auth\.example\.com$/);
  await shoot('phone-more');
  await page.setViewportSize({ width: 320, height: 640 });
  await shoot('phone-more-320');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${stack.origin}/#/`);
  await phoneMore.waitFor();
  assert.equal(await page.locator('[data-phone-more-link] [data-open-new]').count(), 0, 'More was seen: the dot is out');
  await phoneMore.click();
  await phoneRows.first().click();
  await page.waitForFunction(() => /^#\/agent\//.test(window.location.hash));
  await page.setViewportSize({ width: 1440, height: 900 });
  console.log('ok   on a phone, More has the dot, lists three agents and counts the fourth, and a row brings the agent');

  // The hub never kept the address's query: not in its log, not in its files.
  assert.deepEqual(holding(stack.hubDir, SECRET).concat(holding(logDir, SECRET)), [], 'the hub keeps no address');
  assert.deepEqual(errors, []);
  console.log('PASS: an agent\'s open is offered in its pane; Open opens the full address here, Preview brings the pane, and the hub keeps no address.');
} catch (e) {
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-1500)}`);
  throw e;
} finally {
  await stack?.close();
  if (logDir && !process.env.AGORA_E2E_LOGS) rmSync(logDir, { recursive: true, force: true });
}
