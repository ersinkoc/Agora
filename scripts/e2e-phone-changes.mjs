// The phone window (#484, docs/ux/phone.md) on a real node: a running agent's screen offers what it changed and its files, one tap
// each, and they open the review screen and the file browser full-screen. Signs in at desktop size, then shrinks to a phone.
// Uses only a throw-away project and a shell. See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves both themes.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
let failed = false;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`ok   ${message}`); };
const shotDir = process.env.AGORA_SCREENSHOTS;
try {
  stack = await startStack();
  const { page, origin, proj, env, errors, run } = stack;
  page.setDefaultTimeout(20_000);
  const git = (...args) => execFileSync('git', ['-C', proj, ...args], { env }).toString();
  writeFileSync(join(proj, 'app.txt'), `one\ntwo\nthree\n${'more\n'.repeat(40)}`);
  git('add', '.');
  git('commit', '-q', '-m', 'files');
  writeFileSync(join(proj, 'app.txt'), `one\nTWO\nthree\n${'more\n'.repeat(40)}`);
  writeFileSync(join(proj, 'notes.md'), 'new\n');
  run(['agent', 'start', 'shell', '--cwd', proj]);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/`);
  await page.getByText(/shell · /).first().click();
  await page.waitForURL(/#\/agent\//);
  // The node counts changed files every few seconds; the button appears with the count.
  const changes = page.getByRole('button', { name: /^2 files changed$/ });
  await changes.waitFor({ timeout: 40_000 });
  check(true, 'a running agent\'s phone screen offers its 2 changed files');
  await changes.click();
  const list = page.getByRole('listbox', { name: 'Changed files' });
  await list.waitFor();
  check((await list.getByRole('option').count()) === 2, 'the review screen opens full-screen with both files');
  await page.getByText('TWO', { exact: true }).waitFor();
  check(true, 'and shows the change');
  if (shotDir) { mkdirSync(shotDir, { recursive: true }); await page.screenshot({ path: join(shotDir, 'e2e-phone-review.png') }); }
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  await page.getByRole('button', { name: /^Files$/ }).click();
  const tree = page.getByRole('tree', { name: 'Folders and files' });
  await tree.getByRole('treeitem', { name: /^notes\.md/ }).waitFor();
  check(true, 'the Files button opens the file browser');
  await tree.getByRole('treeitem', { name: /^app\.txt/ }).click();
  await page.getByRole('region', { name: 'app.txt' }).getByText('TWO', { exact: true }).waitFor();
  check(true, 'a file opens with its text');
  if (shotDir) await page.screenshot({ path: join(shotDir, 'e2e-phone-files.png') });
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  check(/#\/agent\//.test(page.url()), 'closing it returns to the agent');

  // The narrowest phone the window supports: the review screen still fits, its list and Close reachable, no sideways page scroll.
  await page.setViewportSize({ width: 360, height: 740 });
  await page.getByRole('button', { name: /^2 files changed$/ }).click();
  await list.waitFor();
  await page.getByText('TWO', { exact: true }).waitFor();
  const fits = await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  const close = await page.getByRole('button', { name: 'Close', exact: true }).boundingBox();
  check(fits && (await list.getByRole('option').count()) === 2 && !!close && close.x + close.width <= 360,
    'at 360 px the review screen fits: both files listed, Close in view, no sideways scroll');
  if (shotDir) await page.screenshot({ path: join(shotDir, 'e2e-phone-review-360.png') });
  // t-18715: on a narrower phone than 390 px the file's name has a line of its own, so it is read whole beside no button.
  for (const width of [360, 320]) {
    await page.setViewportSize({ width, height: 740 });
    const head = await page.getByRole('region', { name: 'app.txt' }).evaluate((region) => {
      const bar = region.previousElementSibling, name = bar.querySelector('[title="app.txt"]'), at = (el) => el.getBoundingClientRect();
      const buttons = [...bar.querySelectorAll('button')];
      return { whole: name.scrollWidth <= name.clientWidth, room: name.clientWidth, buttons: buttons.length, under: buttons.every((b) => at(b).top >= at(name).bottom - 1), inside: buttons.every((b) => at(b).left >= 0 && at(b).right <= innerWidth) };
    });
    check(head.whole && head.room >= width * 0.7 && head.buttons === 3 && head.under && head.inside, `at ${width} px the file's name has its own line, its three buttons under it (${JSON.stringify(head)})`);
  }
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
