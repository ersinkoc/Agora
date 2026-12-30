// End-to-end check of a window that turns into the phone layout while an agent's chat is open in the Agents place (t-12201): the window
// is narrowed to a phone's width (with touch where the engine can emulate it) and goes Home, then to the agent's screen. Before the fix
// the agent pane's tab strip, laid out at 0 px for a moment, measured itself forever (React #185) and left the page blank.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-phone-switch.mjs
//   E2E_ENGINE=webkit WEBKIT=<MiniBrowser> node scripts/e2e-phone-switch.mjs
//
// Needs git and Chromium (CHROME=<path>, default: Playwright's cache). The fake ACP agent runs directly on Windows and uses sh elsewhere.
// Uses a throw-away folder; changes nothing else.
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const webkit = process.env.E2E_ENGINE === 'webkit';
let stack;

try {
  stack = await startStack({ hostname: 'Laptop', ...(process.platform === 'win32' ? { nodeEnv: { AGORA_FAKE_ACP_CONFIG: '1' } } : {}) });
  const { page, run, home, proj, origin, errors, bin } = stack;
  page.setDefaultTimeout(20000);
  // A chat agent (the fake one, speaking ACP), as the maintainer's set had it.
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const argv = process.platform === 'win32'
    ? [fake, '--acp']
    : ['/bin/sh', '-c', `AGORA_FAKE_ACP_CONFIG=1 exec '${fake}' --acp`];
  writeFileSync(join(home, 'manifests/fake-chat.toml'), `kind = "fake-chat"\ndisplay_name = "fake-chat"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify(argv)} }\n`);
  const agent = run(['agent', 'start', 'fake-chat', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!agent, `the chat agent started (${agent})`);

  // The window, at a desktop's size: the Agents place with the agent's conversation open.
  await page.goto(`${origin}/#/`);
  await page.click('.shell-bar .shell-place[title="Agents"]');
  await page.getByText(/fake-chat/).first().click();
  await page.getByRole('button', { name: /^Conversation/ }).first().click().catch(() => {});
  await page.waitForSelector('form textarea', { timeout: 30000 });
  // The place's side area open beside the chat: it is what leaves the agent's pane no room once the window is a phone's width.
  const sideShown = () => page.evaluate(() => [...document.querySelectorAll('.shell-side')].some((e) => e.getBoundingClientRect().width > 100));
  if (!(await sideShown())) await page.click('.shell-bar .shell-place[title="Agents"]');
  await page.waitForFunction(() => [...document.querySelectorAll('.shell-side')].some((e) => e.getBoundingClientRect().width > 100), null, { timeout: 10000 }).catch(() => {});
  check(await sideShown(), 'the Agents place\'s side area is open beside the chat');
  for (const text of ['Add a weekly usage chart to the dashboard.', 'rich']) {
    await page.fill('form textarea', text);
    await page.keyboard.press('Enter');
    await page.waitForFunction((t) => document.body.innerText.includes(t), text, { timeout: 15000 }).catch(() => {});
  }
  // The fake agent's "rich" answer ends with a plan: the chat as the maintainer's set had it, its reply drawn.
  check(await page.waitForFunction(() => document.body.innerText.includes('fix the bug'), null, { timeout: 15000 }).then(() => true, () => false), 'the agent\'s rich answer (its plan) is drawn');
  check(await page.locator('.shell').count() === 1 && errors.length === 0, 'the window shows the agent\'s chat with no page errors');

  // The same window turns into the phone layout, then goes Home.
  if (!webkit) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  }
  await page.setViewportSize({ width: 390, height: 844 });
  // Only the hash changes: the same document reflows into the phone layout, as a window being narrowed does. Not a reload.
  await page.goto(`${origin}/#/`);
  const phone = await page.waitForSelector('.phone', { timeout: 15000 }).then(() => true, () => false);
  check(phone, 'narrowed to a phone, the window draws the phone layout');
  check(errors.length === 0, `no page errors at the switch${errors.length ? `: ${errors[0]}` : ''}`);

  // And the agent's own screen there.
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  const agentScreen = await page.waitForFunction(() => !!document.querySelector('.phone') && !!document.querySelector('.phone-title')?.textContent, null, { timeout: 15000 }).then(() => true, () => false);
  check(agentScreen, 'the phone shows the agent\'s screen');
  check(errors.length === 0, `no page errors on the agent's screen${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  console.log('FAIL', e.stack ?? e.message);
  failed = true;
} finally {
  await stack?.close();
}
console.log(failed ? 'FAIL phone switch' : 'ok   phone switch: no update loop, the phone layout and the agent\'s screen drawn');
process.exit(failed ? 1 : 0);
