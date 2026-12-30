// t-17930: two minutes after an agent stopped, the window says once that it has finished and is idle: at 1440 px, where Open goes to the
// agent, and at 390 px, where the line has a row of its own. Nothing comes before that time, for an agent the person looks at, or twice.
// About three and a half minutes, since the wait is the real one. See browser-harness.mjs for prerequisites.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const WAIT = 120_000, shots = process.env.SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const failures = [];
const check = (ok, words) => { if (!ok) failures.push(words); console.log(`${ok ? 'ok  ' : 'FAIL'} ${words}`); };
const stack = await startStack({ fresh: true });
try {
  const { page, run, home, proj, origin, bin, errors } = stack;
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/idling.toml'), `kind = "idling"\ndisplay_name = "Idling fixture"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`);
  const start = () => { const id = run(['agent', 'start', 'idling', '--cwd', proj]).match(/agent-\d+/)?.[0]; assert.ok(id); return id; };
  const [looked, one, two] = [start(), start(), start()];
  const work = (id) => { run(['agent', 'prompt', id, 'hold', '--wait', '--timeout', '60']); };
  const line = page.locator('[data-idle-notice]');
  // Every line that comes, in order, whoever looks.
  await page.addInitScript(() => { window.__lines = []; new MutationObserver(() => {
    const words = document.querySelector('[data-idle-notice] .updated-notice__text')?.textContent.replace(/[\u2068\u2069]/g, '') ?? '';
    if (words !== (window.__last ?? '')) { window.__last = words; if (words) window.__lines.push(words); }
  }).observe(document, { subtree: true, childList: true, characterData: true }); });
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${looked}`)}`); await page.reload();
  await page.locator('form textarea').waitFor();
  await page.waitForTimeout(4000);
  // This one ends its turn while the person looks at it.
  work(looked); await page.waitForTimeout(1000);
  await page.evaluate(() => { location.hash = '#/'; });
  await page.waitForTimeout(500);
  work(one); const stopped = Date.now();
  await page.waitForTimeout(15_000);
  work(two);
  await page.waitForTimeout(Math.max(0, stopped + WAIT - 5000 - Date.now()));
  check((await page.evaluate(() => window.__lines.length)) === 0, 'nothing is said before the two minutes, nor of the agent that was looked at');
  const focus = await page.evaluate(() => document.activeElement?.tagName);
  await line.waitFor({ timeout: 15000 });
  check(Date.now() - stopped >= WAIT - 1500, `the line came ${Math.round((Date.now() - stopped) / 1000)} s after the agent stopped`);
  check(/has finished and is idle$/.test(await page.evaluate(() => window.__lines[0])), `it says: ${await page.evaluate(() => window.__lines[0])}`);
  check(await page.evaluate(() => document.activeElement?.tagName) === focus, 'the focus stayed where it was');
  if (shots) await page.screenshot({ path: join(shots, 'idle-line-1440.png') });
  await line.getByRole('button', { name: 'Open', exact: true }).click();
  await page.waitForFunction((id) => decodeURIComponent(location.hash).endsWith(`/${id}`), one);
  check(await line.count() === 0, 'Open goes to the agent and takes the line away');
  await page.evaluate(() => { location.hash = '#/'; });
  await page.setViewportSize({ width: 390, height: 844 });
  await line.waitFor({ timeout: 90_000 });
  const box = await line.boundingBox(), foot = await page.locator('.phone__foot').first().boundingBox();
  check(box.x >= 0 && box.x + box.width <= 390 && (!foot || box.y + box.height <= foot.y + 1), 'at 390 px the line is inside the page and above its foot');
  if (shots) await page.screenshot({ path: join(shots, 'idle-line-390.png') });
  await page.mouse.move(5, 5);
  await line.waitFor({ state: 'detached', timeout: 12000 });
  check(true, 'it goes by itself');
  const said = await page.evaluate(() => window.__lines);
  check(said.length === 2 && said[0] !== said[1], `two lines in all: ${JSON.stringify(said)}`);
  check(errors.length === 0, `no page errors ${errors.join(' | ')}`);
} finally { await stack.close(); }
console.log(failures.length ? `FAIL: ${failures.length}` : 'PASS');
process.exit(failures.length ? 1 : 0);
