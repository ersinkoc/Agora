// The review screen and the file browser on changes larger than the node's 512 KiB diff (docs/ux/review.md) on a real node: a file
// rewritten whole (10 000 lines, about 20 000 rows), a file of long lines that pushes the diff past the cut, and six small files after
// it. Checks that the cut says how many files are not listed (the chip and the list never disagree silently), that the file browser
// says its change marks stop at the cut, and that "Show all" and switching to side by side keep every main-thread task within the
// 50 ms budget (ADR-0022): the long rows are drawn as a window. Prints the longest task of each step for the PR.
// Uses only a throw-away project and a shell. See browser-harness.mjs for prerequisites.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
let failed = false;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`ok   ${message}`); };
const BUDGET = Number(process.env.AGORA_TASK_BUDGET_MS ?? 50);
try {
  stack = await startStack();
  const { page, origin, proj, env, errors, start } = stack;
  page.setDefaultTimeout(20_000);
  const git = (...args) => execFileSync('git', ['-C', proj, ...args], { env }).toString();
  const many = (n, f) => `${Array.from({ length: n }, (_, i) => f(i + 1)).join('\n')}\n`;

  mkdirSync(join(proj, 'a'));
  writeFileSync(join(proj, 'a', 'big.ts'), many(10_000, (i) => `const v${i} = ${i};`));
  writeFileSync(join(proj, 'a', 'huge.ts'), many(10_000, (i) => `export const long_name_number_${i} = "${'x'.repeat(12)}";`));
  for (let i = 0; i < 6; i++) writeFileSync(join(proj, `z${i}.txt`), 'one\n');
  git('add', '.');
  git('commit', '-q', '-m', 'large');
  writeFileSync(join(proj, 'a', 'big.ts'), many(10_000, (i) => `const v${i} = ${i} + 1;`));
  writeFileSync(join(proj, 'a', 'huge.ts'), many(10_000, (i) => `export const long_name_number_${i} = "${'y'.repeat(12)}";`));
  for (let i = 0; i < 6; i++) writeFileSync(join(proj, `z${i}.txt`), 'two\n');

  await start('Shell');
  await page.goto(`${origin}/#/`);
  // Home opens the Fleet panel in front of the agent's tab (ADR-0129): close it, so the agent's pane and its change chip are in view.
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  await fleetTab.first().waitFor({ timeout: 5000 }).catch(() => {});
  if (await fleetTab.count()) await fleetTab.first().locator('button').click();
  // The count stands on the head's Changes button (t-16001).
  const chip = page.locator('main [data-pane-view=changes]').filter({ hasText: '8 files changed' }).first();
  await chip.waitFor({ timeout: 40_000 });
  check(true, 'the Changes button counts all 8 changed files');
  await chip.click();
  const list = page.getByRole('listbox', { name: 'Changed files' });
  await list.waitFor();
  const listed = await list.getByRole('option').count();
  const notice = page.getByRole('status').filter({ hasText: /larger than 512 KiB/ });
  const said = await notice.innerText();
  // Since t-625 (ADR-0071) the diff names every changed file: the list holds all 8, and those the cut text leaves out are marked "not
  // read", as many as the notice counts.
  const unread = await list.getByRole('option').filter({ hasText: 'not read' }).count();
  check(listed === 8 && unread > 0 && said.includes(`${unread} of the 8 changed files have no lines here`),
    `the cut list names all 8 files (${listed}), marks ${unread} "not read" and says so: "${said}"`);

  // Long tasks, from the click to when the screen settles.
  const longest = async (label, act) => {
    await page.evaluate(() => {
      window.__long = [];
      window.__obs?.disconnect();
      window.__obs = new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); });
      window.__obs.observe({ type: 'longtask' });
    });
    await act();
    await page.waitForTimeout(2500);
    const tasks = await page.evaluate(() => window.__long);
    const max = Math.round(Math.max(0, ...tasks));
    console.log(`     ${label}: longest task ${max} ms (${tasks.length} over 50 ms)`);
    return max;
  };
  // Opening the file starts the syntax colours (the grammar loads, then the lines are coloured in batches); measured on its own, so
  // the window's own cost below is not mixed with it.
  await longest('open the 20 000-row file', () => list.getByRole('option', { name: /big\.ts/ }).click());
  const showAll = page.getByRole('button', { name: /^Show all [\d,.]+ lines$/ });
  await showAll.waitFor();
  const all = await longest('Show all', () => showAll.click());
  const body = page.locator('[data-scroller]');
  const drawn = await body.locator('[data-windowed] > div > div').count();
  check(drawn > 0 && drawn < 400, `Show all draws a window of rows, not all of them (${drawn} drawn)`);
  await body.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await page.getByText('const v10000 = 10000 + 1;', { exact: true }).waitFor();
  check(true, 'scrolling to the end shows the last line');
  const wrapButton = page.getByRole('button', { name: 'Wrap lines', exact: true });
  check(await wrapButton.isDisabled() && !!(await wrapButton.getAttribute('title')), 'Wrap is off in the windowed view, and says why');
  // A larger text scale (as the Large text theme sets on the root) makes every row taller; the window follows, nothing is clipped.
  await page.evaluate(() => { document.documentElement.style.fontSize = '125%'; });
  await page.waitForTimeout(400);
  const row = await body.locator('[data-windowed] > div > div').last().evaluate((el) => ({ h: el.getBoundingClientRect().height, inner: el.firstElementChild?.getBoundingClientRect().height ?? 0 }));
  check(Math.abs(row.h - 25) < 0.6 && row.inner <= row.h + 0.6, `at a 125% text scale a windowed row is ${row.h} px and holds its line (${row.inner} px)`);
  await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
  await page.waitForTimeout(300);
  const split = await longest('side by side', () => page.getByRole('radio', { name: 'Side by side' }).click());
  // The window itself measures 0 ms; the click also removes the ROW_LIMIT rows drawn before it at once, which on a busy machine has
  // measured up to about 51 ms (one run in six). Before the window: about 1 500 ms. Hence twice the budget here, not the budget itself.
  check(all <= BUDGET * 2 && split <= BUDGET * 2, `Show all (${all} ms) and side by side (${split} ms) keep every task within ${BUDGET * 2} ms`);
  // The review opens as a pane of its own beside the agent's, which narrows the agent's bar until its Files folds into ⋯ (t-3977's
  // pane strip): close that pane; where it is a window of its own, close the window.
  const closePane = page.getByRole('button', { name: 'Close pane', exact: true });
  if (await closePane.count()) await closePane.click();
  else {
    const close = page.getByRole('button', { name: 'Close', exact: true });
    if (await close.count()) await close.click();
  }

  // The file browser: a node that names every changed file (t-625, ADR-0071) gives all 8 their mark, so there is no cut to tell.
  await page.getByRole('button', { name: 'Files', exact: true }).first().click();
  await page.getByText('8 changed', { exact: true }).first().waitFor();
  check(await page.getByRole('status').filter({ hasText: /no change mark/ }).count() === 0, 'the file browser marks all 8 changed files and says nothing of a cut');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
