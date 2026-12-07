// t-4126 on a real node: a pane's ⋯ Restart… stops the agent after asking, then opens the Start window with the agent's machine, folder
// and kind chosen; Start there starts a new agent in the same place, and the old one is in the closed list. Run for an agent started in
// the project's folder and for one started in an isolated working copy (its own folder is the one the window chooses).
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-restart-agent.mjs
// See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves the confirm and the prefilled window in both themes.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { openStart, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const SHELL = process.platform === 'win32' ? ['cmd.exe'] : ['sh'];

let stack;
try {
  stack = await startStack({ shellLaunch: SHELL });
  const { page, origin, errors } = stack;
  page.setDefaultTimeout(30_000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `restart-${name}-${theme}.png`) });
    }
  };
  const dialog = page.getByRole('dialog', { name: 'Start an agent' });
  // The folder the window chose, and the agent kind it chose, once the folder was looked at.
  const chosen = async () => {
    await page.waitForFunction(() => [...document.querySelectorAll('[role=dialog] button')].some((b) => b.textContent === 'Start') || !!document.querySelector('[role=dialog] [role=alert]'), null, { timeout: 60000 });
    // The machine lists its kinds after the folder is chosen; the restarted agent's kind is chosen once they are there.
    await page.waitForFunction(() => !!document.querySelector('[role=dialog] [role=radiogroup][aria-label="Which agent"] [role=radio][aria-checked=true]'), null, { timeout: 60000 });
    const kind = await dialog.getByRole('radiogroup', { name: 'Which agent' }).getByRole('radio', { checked: true }).getAttribute('aria-label');
    return { kind };
  };
  const running = () => page.evaluate(() => Number(/(\d+)/.exec(document.querySelector('nav.shell-bar [aria-label^="Agents"]')?.getAttribute('aria-label') ?? '')?.[1] ?? 0));

  const startOne = async (isolated) => {
    await page.goto(`${origin}/#/`);
    await openStart(page);
    await dialog.waitFor();
    await page.waitForFunction(() => !!document.querySelector('[role=dialog] input:not([type])')?.value || !!document.querySelector('[role=dialog] li button'), null, { timeout: 60000 });
    if (await dialog.locator('input:not([type])').inputValue()) await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
    else await dialog.locator('li button').first().click();
    await chosen();
    await dialog.getByRole('radio', { name: 'Shell', exact: true }).click();
    if (isolated) await dialog.getByRole('checkbox', { name: 'Create an isolated working copy' }).check();
    await dialog.getByRole('button', { name: 'Start', exact: true }).click();
    await dialog.waitFor({ state: 'detached', timeout: 90000 });
  };

  for (const isolated of [false, true]) {
    const what = isolated ? 'an agent in an isolated working copy' : 'an agent in the project folder';
    await startOne(isolated);
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Agents');
    // The agent in a pane of the window (a start opens its full-size page).
    await page.getByRole('button', { name: /^Pane options/ }).first().click();
    await page.getByRole('menuitem', { name: 'Show…' }).click();
    await page.getByRole('menuitemradio').filter({ hasText: /shell/ }).first().click();
    await page.waitForFunction(() => /\b1\b/.test(document.querySelector('nav.shell-bar [aria-label^="Agents"]')?.getAttribute('aria-label') ?? ''), null, { timeout: 60000 });
    const before = await running();

    // The pane's ⋯ → Restart… asks first, in Close agent's confirm.
    await page.getByRole('button', { name: /^Pane options: / }).first().click();
    await page.getByRole('menuitem', { name: 'Restart…' }).click();
    const confirm = page.getByRole('alertdialog');
    await confirm.waitFor();
    assert.match(await confirm.locator('h2').innerText(), /^Restart .+\?$/);
    if (!isolated) await shoot('confirm');
    await confirm.getByRole('button', { name: 'Stop and restart…', exact: true }).click();

    // Once the agent is closed the Start window opens with its machine, folder and kind; nothing has started yet.
    await dialog.waitFor({ timeout: 60000 });
    await confirm.waitFor({ state: 'detached' });
    const folder = await dialog.locator('input:not([type])').inputValue();
    if (folder) await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
    const { kind } = await chosen();
    assert.equal(kind, 'Shell', `${what}: the window chose the agent's kind`);
    if (isolated) assert.match(folder, /\.agora|worktree|wt/i, `${what}: the window chose the agent's own folder, not the project's (${folder})`);
    else assert.ok(folder.length > 0, `${what}: the window chose the agent's folder`);
    if (!isolated) await shoot('window');
    assert.equal(await running(), before - 1, `${what}: the old agent stopped and nothing new started before Start`);
    await dialog.getByRole('button', { name: 'Start', exact: true }).click();
    await dialog.waitFor({ state: 'detached', timeout: 90000 });
    // As any start, it shows the new agent; the window's Agents count says it runs.
    await page.waitForURL((u) => u.hash.startsWith('#/agent/'), { timeout: 60000 });
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Agents');
    await page.waitForFunction((n) => Number(/(\d+)/.exec(document.querySelector('nav.shell-bar [aria-label^="Agents"]')?.getAttribute('aria-label') ?? '')?.[1] ?? 0) === n, before, { timeout: 60000 });
    console.log(`ok   ${what}: Restart… asked, stopped it, and Start in the prefilled window started a new one in the same folder`);

    // Clean up for the next round: close the new agent, from its pane.
    await page.getByRole('button', { name: /^Pane options/ }).first().click();
    await page.getByRole('menuitem', { name: 'Show…' }).click();
    await page.getByRole('menuitemradio').filter({ hasText: /shell/ }).first().click();
    await page.getByRole('button', { name: /^Pane options: / }).first().click();
    await page.getByRole('menuitem', { name: 'Close agent' }).click();
    await confirm.getByRole('button', { name: 'Close agent', exact: true }).click();
    await confirm.waitFor({ state: 'detached', timeout: 60000 });
    await page.waitForFunction(() => !/\b[1-9]\d*\b/.test(document.querySelector('nav.shell-bar [aria-label^="Agents"]')?.getAttribute('aria-label') ?? ''), null, { timeout: 60000 });
  }
  assert.deepEqual(errors, [], 'no page errors');
  console.log('ok   e2e-restart-agent');
} catch (e) {
  const p = stack?.page;
  if (p) console.log('DUMP', JSON.stringify(await p.evaluate(() => ({ url: location.hash, nav: [...document.querySelectorAll("nav.shell-bar button")].map((b) => b.getAttribute("aria-label")), dlg: document.querySelector("[role=dialog],[role=alertdialog]")?.textContent?.slice(0, 400), body: document.body.innerText.slice(0, 600) })).catch((x) => String(x))));
  throw e;
} finally {
  await stack?.close();
}
