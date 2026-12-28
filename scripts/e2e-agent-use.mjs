// t-11669 (ADR-0197 window step 2) in a real browser: a machine's row lists what each of its agents uses, from the readings its node sends
// (the node measures every running agent every 10 s, once the hub agreed on agent.resources.v1). One machine, an agent (agora-fake-agent over
// ACP) and a shell:
//   1. Within 60 s the Machines place draws "Agents on this machine" with a row for each agent, a CPU share and a memory figure in words.
//   2. The table is sorted by CPU, the agent's name opens the agent, and the sort buttons say which column is sorted (aria-sort).
//   3. Both themes pass axe on the table, and the row is still readable at a narrow width.
//   4. The agent's pane head figure and its breakdown (step 3). 5. The Agents list's default card says what the agent uses (step 4).
//   6. The shell's breakdown names its running `sleep` under "Running longest" (t-11929).
// Only agora-fake-agent and a shell are used; see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes agent-use-e2e-{dark,light,narrow}.png.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { checkA11y, root, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(bin ? join(bin, '..') : join(root, 'target/debug'), 'agora-fake-agent');
const manifest = `kind = "fake-acp"\ndisplay_name = "fake-acp"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`;

let stack;
try {
  stack = await startStack({ hostname: 'laptop-host' });
  const { page, run, home, proj, errors } = stack;
  page.setDefaultTimeout(15000);
  writeFileSync(join(home, 'manifests/fake-acp.toml'), manifest);
  const chat = run(['agent', 'start', 'fake-acp', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  // t-11929: the shell runs a program of its own, so its breakdown has a child to name (part 5).
  if (shell) setTimeout(() => { try { run(['agent', 'prompt', shell, 'sleep 300']); } catch { /* checked in part 6 */ } }, 2000);
  check(!!chat && !!shell, `a chat agent (${chat}) and a shell (${shell}) started`);
  await goPlace(page, 'Machines');
  await page.locator('[data-machine-health-row="laptop"] [data-machine-page]').first().click();
  const table = page.locator('[data-agent-use]');
  const drawn = await table.waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false);
  check(drawn, 'the machine row lists what its agents use, from the node\'s readings');
  if (drawn) {
    // Both agents are read in the same round, but a reading can arrive a moment apart.
    await page.waitForFunction(() => document.querySelectorAll('[data-agent-use] tbody tr').length >= 2, null, { timeout: 30_000 }).catch(() => {});
    const rows = await table.locator('tbody tr').count();
    check(rows >= 1, `one row per agent with a reading (${rows})`);
    // Each agent of the machine is listed once on its page: the table holds those with a reading, the list below the others.
    const hrefs = await page.locator('main a[href^="#/agent/"]').evaluateAll((els) => els.map((e) => e.getAttribute('href')));
    check(hrefs.length > 0 && new Set(hrefs).size === hrefs.length, `no agent is listed twice on the machine page (${hrefs.length} links)`);
    const first = (await table.locator('tbody tr').first().locator('td').allInnerTexts()).map((s) => s.trim());
    check(/^(\d+%|<1%)$/.test(first[1] ?? ''), `its CPU is a share in words ("${first[1]}")`);
    check(/^\d+(\.\d)? (B|KB|MB|GB)$/.test(first[2] ?? ''), `its memory is in words ("${first[2]}")`);
    check(/^\d+$/.test(first[3] ?? ''), `and its processes a count ("${first[3]}")`);
    check((await table.locator('th[aria-sort="descending"]').innerText()) === 'CPU', 'sorted by CPU, most first (aria-sort)');
    await table.getByRole('button', { name: 'Sort by Memory' }).click();
    check((await table.locator('th[aria-sort="descending"]').innerText()) === 'Memory', 'sorting by Memory says so');
    const rest = await table.locator('.agent-use__rest').innerText().catch(() => '');
    check(rest === '' || /^The rest of the machine: (\d+%|<1%) CPU, .* memory$/.test(rest), `and the rest of the machine is said once the machine reports its own figures ("${rest}")`);
    await checkA11y(page, { include: '[data-agent-use]', label: 'the machine\'s per-agent table', themes: ['dark', 'light'] });
    if (shots) {
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
        await page.screenshot({ path: join(shots, `agent-use-e2e-${theme}.png`) });
      }
    }
    // The agent's name is the link: it opens the agent.
    await table.locator('tbody tr').first().locator('td a').click();
    check(await page.waitForURL(/#\/agent\//, { timeout: 10_000 }).then(() => true, () => false), 'the agent\'s name opens the agent');
    // Narrow: the row becomes a list, the name above its figures.
    await page.evaluate(() => { window.location.hash = '#/machines/laptop'; });
    await page.setViewportSize({ width: 480, height: 900 });
    await table.waitFor({ state: 'visible' });
    await page.evaluate(() => document.querySelector('[data-agent-use]')?.scrollIntoView({ block: 'center' }));
    // The container query follows the width a frame later.
    const narrow = await page.waitForFunction(() => { const tr = document.querySelector('[data-agent-use] tbody tr'); return tr && getComputedStyle(tr).display === 'flex' ? 'flex' : false; }, null, { timeout: 10_000 }).then(() => 'flex', () => 'not a list item');
    check(narrow === 'flex', `at a narrow width a row is a list item (${narrow})`);
    // The sort stays at a narrow width as three visible buttons, and nothing inside the table is focusable without a box.
    const tiny = await table.evaluate((el) => [...el.querySelectorAll('button, a, [tabindex]')].filter((n) => { const r = n.getBoundingClientRect(); return r.width < 2 || r.height < 2; }).length);
    check(tiny === 0, `at a narrow width no control of the table is invisible (${tiny})`);
    const sorts = await table.locator('thead .agent-use__sort').evaluateAll((els) => els.filter((n) => n.getBoundingClientRect().height >= 20).length);
    check(sorts === 3, `and its three sort buttons are still there to press (${sorts})`);
    if (shots) {
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
        await page.evaluate(() => document.querySelector('[data-agent-use]')?.scrollIntoView({ block: 'center' }));
        await page.screenshot({ path: join(shots, `agent-use-e2e-narrow-${theme}.png`) });
      }
    }
  }
  // 4. Step 3: the agent's pane head says what it uses in the table's words, and its breakdown opens by keyboard (agent-272's spec).
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate((id) => { window.location.hash = `#/agent/${encodeURIComponent(`laptop/${id}`)}`; }, chat);
  const fig = page.locator('[data-agent-use-figure]').first();
  const headShown = await fig.waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false);
  check(headShown, "the agent's pane head says what it uses");
  if (headShown) {
    const words = (await fig.innerText()).trim();
    check(/^(\d+%|<1%) CPU · \d+(\.\d)? (B|KB|MB|GB)$/.test(words), `in the table's words ("${words}")`);
    await fig.focus();
    await page.keyboard.press('Enter');
    const pop = page.locator('[data-agent-use-breakdown]');
    check(await pop.waitFor({ state: 'visible', timeout: 5000 }).then(() => true, () => false), 'Enter on the figure opens its breakdown');
    check(await pop.evaluate((el) => el === document.activeElement && el.getAttribute('role') === 'dialog'), 'focus moves into it, a named dialog');
    check((await fig.getAttribute('aria-expanded')) === 'true', 'and the figure says it is open');
    const labels = await pop.locator('dt').allInnerTexts();
    check(labels.slice(0, 3).join('|') === 'Processor|Memory|Processes', `it lists processor, memory and processes (${labels.join(', ')})`);
    const box = await pop.boundingBox();
    check(!!box && box.x >= 0 && box.x + box.width <= 1440 && box.y >= 0 && box.y + box.height <= 900, 'it sits inside the window');
    await checkA11y(page, { include: '[data-agent-use-breakdown]', label: "the agent's breakdown", themes: ['dark', 'light'] });
    if (shots) {
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
        await page.screenshot({ path: join(shots, `agent-use-e2e-head-${theme}.png`) });
      }
    }
    await page.keyboard.press('Escape');
    check(await pop.count() === 0 && await fig.evaluate((el) => el === document.activeElement), 'Escape closes it and focus is back on the figure');
    await page.keyboard.press('Enter');
    await pop.waitFor({ state: 'visible', timeout: 5000 });
    await page.keyboard.press('Tab');
    const after = await page.evaluate(() => ({ open: !!document.querySelector('[data-agent-use-breakdown]'), onFigure: !!document.activeElement?.hasAttribute('data-agent-use-figure'), inBody: document.activeElement === document.body }));
    check(!after.open && !after.onFigure && !after.inBody, `Tab out of it closes it and goes on past the figure (${JSON.stringify(after)})`);
    // The agent shown full size (this page): its bar keeps the figure near the threshold and leaves it out under 640 px (the machine's
    // table still has it). A pane's head does the same by its own width (app.css, the agent-body container).
    await page.setViewportSize({ width: 700, height: 800 });
    await page.waitForTimeout(400);
    if (shots) await page.screenshot({ path: join(shots, 'agent-use-e2e-head-near.png') });
    check(await fig.isVisible(), 'at 700 px the bar keeps the figure');
    await page.setViewportSize({ width: 600, height: 800 });
    await page.waitForTimeout(400);
    check(!(await fig.isVisible()), 'under 640 px it leaves the bar');
  }
  // 5. Step 4: the Agents list's default card says what the agent uses on its second line ("12% · 1.2 GB", the whole words in its title),
  // beside the model, and the line still fits.
  // From the agent shown full size (part 4) back to the window's own frame, whose Agents place has the list.
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => { window.location.hash = '#/'; });
  await page.locator('nav.shell-bar').waitFor({ state: 'visible' });
  await goPlace(page, 'Agents');
  const line = page.locator(`[data-agent-row="laptop/${chat}"] [data-agent-use-line]`).first();
  const listed = await line.waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false);
  check(listed, "the agent's card in the Agents list says what it uses");
  if (listed) {
    const words = (await line.innerText()).trim();
    check(/^(\d+%|<1%) · \d+(\.\d)? (B|KB|MB|GB)$/.test(words), `in short words ("${words}")`);
    check(/processor time · .* of memory/.test((await line.getAttribute('title')) ?? ''), 'its title says what each figure is of');
    const fit = await page.locator(`[data-agent-row="laptop/${chat}"] [data-agent-facts]`).first().evaluate((el) => {
      const model = el.querySelector('[data-agent-model-line]')?.getBoundingClientRect();
      return { over: el.scrollWidth - el.clientWidth, model: model ? Math.round(model.width) : 0 };
    });
    check(fit.over <= 0 && fit.model >= 24, `the line still fits, the model keeps room (${JSON.stringify(fit)})`);
    if (shots) {
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
        await page.screenshot({ path: join(shots, `agent-use-e2e-list-${theme}.png`) });
      }
      await page.emulateMedia({ colorScheme: null });
    }
  }
  // 6. t-11929: the node names an agent's children. The shell's `sleep` is listed under "Running longest" by its program name, with its
  // CPU share, once the node read it twice (a reading every 10 s).
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate((id) => { window.location.hash = `#/agent/${encodeURIComponent(`laptop/${id}`)}`; }, shell);
  const shellFig = page.locator('[data-agent-use-figure]').first();
  if (await shellFig.waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false)) {
    await shellFig.click();
    const kid = page.locator('[data-agent-use-breakdown] [data-agent-use-children] li', { hasText: 'sleep' });
    const listed = await kid.first().waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false);
    const row = listed ? (await kid.first().innerText()).replace(/\s+/g, ' ').trim() : '';
    check(listed && /^sleep\b.*(\d+%|<1%)$/.test(row), `the shell's breakdown names its child under Running longest ("${row}")`);
    if (shots) await page.screenshot({ path: join(shots, 'agent-use-e2e-children.png') });
    await page.keyboard.press('Escape');
  } else check(false, "the shell's pane says what it uses");
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'agent-use-e2e-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
