// A new person's first window (follow-ups, t-4097's leftovers): every other browser script starts its shell on Agents (`chooseFrame`),
// so none sees the window a person gets with nothing stored but the sign-in. Here a real hub and node, and a window with no frame, place
// or grouping chosen: it must draw the window shell (the default, t-3703) on Home, with Home in front in the icon bar and its main area
// drawn, and no page error. AGORA_E2E_FRAME is not read: a first load has no frame chosen.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-first-load.mjs
// E2E_ENGINE=webkit runs it in WebKit (browser-harness.mjs).
import { startStack } from './browser-harness.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

const stack = await startStack({ fresh: true });
try {
  const { page, errors } = stack;
  await page.locator('nav.shell-bar, .ide').first().waitFor({ timeout: 30000 });
  const stored = await page.evaluate(() => ({ frame: localStorage.getItem('agora.shell'), place: localStorage.getItem('agora.shell.place') }));
  check(stored.frame === null, `no frame was chosen before the window opened (agora.shell ${stored.frame})`);
  check(await page.locator('nav.shell-bar').count() === 1 && await page.locator('.ide').count() === 0, 'the window draws the shell, its default');
  const current = await page.locator('nav.shell-bar [aria-current="page"]').first().getAttribute('aria-label');
  check(/^Home\b/.test(current ?? ''), `Home is the place in front (${current})`);
  const main = page.locator('main[data-place="home"]');
  check(await main.count() === 1, 'the main area draws Home');
  check(((await main.innerText()).trim().length) > 0, 'Home says something (not an empty main area)');
  await page.reload();
  await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
  const again = await page.locator('nav.shell-bar [aria-current="page"]').first().getAttribute('aria-label');
  check(/^Home\b/.test(again ?? ''), `after a reload it is still Home (${again})`);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
} finally {
  await stack.close();
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);
