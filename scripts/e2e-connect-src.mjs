// t-583 W002: the window's page, opened under a name the hub is reached by (not a loopback one), may open WebSockets to its own origin
// only (`connect-src 'self' wss://A ws://A`, `app_csp` in crates/agora-hub/src/web.rs), and still signs in and shows the live fleet over
// that connection; a WebSocket to any other host is refused by the policy. Under a loopback name (the harness's own page) the policy is
// the plain one (`ws: wss:`): a proxy that kept the target's Host, the desktop app's tunnel. Chromium maps `hub.test` to this machine.
// See browser-harness.mjs for prerequisites.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { chooseFrame } from './e2e-frame.mjs';

let stack;
let browser;
let failed = false;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`ok   ${message}`); };
const connectSrc = (csp) => (csp ?? '').split(';').map((d) => d.trim()).find((d) => d.startsWith('connect-src')) ?? '';
try {
  stack = await startStack();
  const { page, origin, port, run, hubDir } = stack;
  page.setDefaultTimeout(15_000);

  // The harness's page is on `localhost`: the plain policy.
  const plain = await page.request.get(`${origin}/`);
  check(connectSrc(plain.headers()['content-security-policy']) === "connect-src 'self' ws: wss:",
    `a loopback name keeps the plain policy: ${connectSrc(plain.headers()['content-security-policy'])}`);

  const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
  browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox', '--host-resolver-rules=MAP hub.test 127.0.0.1'] });
  const namedContext = await browser.newContext({ ignoreHTTPSErrors: true });
  await chooseFrame(namedContext);
  // The left list opens grouped by project (t-2306); this script looks for machines.
  await namedContext.addInitScript(() => { try { if (localStorage.getItem('agora.fleet.group') === null) localStorage.setItem('agora.fleet.group', 'machine'); } catch { /* the default then */ } });
  const named = await namedContext.newPage();
  named.setDefaultTimeout(15_000);
  const errors = [];
  named.on('pageerror', (e) => errors.push(e.message));
  const at = `https://hub.test:${port}`;
  const doc = await named.goto(`${at}/`);
  const csp = doc?.headers()['content-security-policy'];
  check(connectSrc(csp) === `connect-src 'self' wss://hub.test:${port} ws://hub.test:${port}`,
    `under a name, the page may connect to its own origin only: ${connectSrc(csp)}`);

  // Signed in under that name, the live connection works: the fleet shows the machine.
  await named.fill('input', run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await named.click('button[type=submit]');
  await named.waitForSelector('text=Start an agent', { timeout: 20_000 });
  // The machine by its id: its label is the host's name, which Windows always reports (`WHITE`, not `laptop`).
  await named.locator('aside section[data-machine-id="laptop"]').first().waitFor({ timeout: 30_000 });
  check(true, 'the page signs in and shows the live fleet over its own WebSocket origin');

  // Any other host is refused by the policy (the browser reports a violation and never connects).
  const refused = await named.evaluate(() => new Promise((resolve) => {
    document.addEventListener('securitypolicyviolation', (e) => resolve(`${e.violatedDirective} ${e.blockedURI}`), { once: true });
    try { new WebSocket('wss://elsewhere.test:4443/'); } catch (e) { resolve(`threw ${e.name}`); }
    setTimeout(() => resolve('allowed'), 3000);
  }));
  check(refused.startsWith('connect-src') || refused.startsWith('threw SecurityError'), `a WebSocket to another host is refused: ${refused}`);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await browser?.close();
  await stack?.close();
}
process.exit(failed ? 1 : 0);
