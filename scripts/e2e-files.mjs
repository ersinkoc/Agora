// The file browser (docs/ux/main-window.md, Files) on a real node, in its window and in a pane: the folder tree with the changed
// files and folders marked, open files as tabs, the path bar, change marks in the gutter, search in a file, the changed-only list,
// a 20 000-line file drawn a screenful at a time, and letters typed in the view staying there (the window's `n` must not act).
// Uses only a throw-away project and a shell. See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves both themes.
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { openLayout } from './e2e-frame.mjs';

let stack;
let failed = false;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`ok   ${message}`); };
const shotDir = process.env.AGORA_SCREENSHOTS;
try {
  stack = await startStack();
  const { page, origin, proj, env, errors, start } = stack;
  page.setDefaultTimeout(15_000);
  const git = (...args) => execFileSync('git', ['-C', proj, ...args], { env }).toString();
  const lines = (n, edit = {}) => `${Array.from({ length: n }, (_, i) => edit[i + 1] ?? `line ${i + 1}`).join('\n')}\n`;

  mkdirSync(join(proj, 'src', 'deep'), { recursive: true });
  writeFileSync(join(proj, 'src', 'deep', 'core.txt'), lines(30));
  writeFileSync(join(proj, 'src', 'keep.txt'), 'unchanged\n');
  writeFileSync(join(proj, 'big.txt'), lines(20_000));
  writeFileSync(join(proj, 'README.md'), '# project\n');
  writeFileSync(join(proj, 'src', 'app.ts'), 'export const greeting = "hello"; // said once\n');
  git('add', '.');
  git('commit', '-q', '-m', 'files');
  writeFileSync(join(proj, 'src', 'deep', 'core.txt'), lines(30, { 5: 'line five', 20: 'needle here' }));
  writeFileSync(join(proj, 'notes.md'), 'new notes\n');

  await start('Shell');
  const agentKey = decodeURIComponent(page.url().split('#/agent/')[1]);
  await page.goto(`${origin}/#/`);
  // Home opens the Fleet panel in front of the agent's tab (ADR-0129): close it, so the agent's pane and its Files button are in view.
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  await fleetTab.first().waitFor({ timeout: 5000 }).catch(() => {});
  if (await fleetTab.count()) await fleetTab.first().locator('button').click();
  await page.getByRole('button', { name: 'Files', exact: true }).first().click();
  const tree = page.getByRole('tree', { name: 'Folders and files' });
  await tree.waitFor();
  const item = (name) => tree.getByRole('treeitem', { name: new RegExp(`^${name.replace('.', '\\.')}`) });
  await item('src').waitFor();
  // The marks arrive with the workspace's diff, read alongside the folders.
  check(await item('src').locator('[title="Holds changed files"]').waitFor().then(() => true, () => false), 'a folder holding a changed file is marked');
  check(await item('notes.md').getByText('A', { exact: true }).waitFor().then(() => true, () => false), 'a new file carries its status letter');
  // Keys: the tree is one Tab stop; arrows move, Right opens a folder and goes into it, Left goes back up and closes it.
  check(await tree.locator('[role=treeitem][tabindex="0"]').count() === 1, 'the tree is a single Tab stop');
  const focusedName = () => page.evaluate(() => document.activeElement?.getAttribute('data-path'));
  await item('src').focus();
  await page.keyboard.press('ArrowRight');
  await item('deep').waitFor();
  check(await item('src').getAttribute('aria-expanded') === 'true', 'Right opens a folder');
  await page.keyboard.press('ArrowRight');
  check(await focusedName() === 'src/deep', 'Right again moves into it');
  await page.keyboard.press('ArrowLeft');
  check(await focusedName() === 'src', 'Left goes to the parent');
  await page.keyboard.press('ArrowLeft');
  check(await item('src').getAttribute('aria-expanded') === 'false', 'Left again closes it');
  await page.keyboard.press('ArrowDown');
  const below = await focusedName();
  check(!!below && below !== 'src' && await tree.locator(`[role=treeitem][tabindex="0"][data-path="${below}"]`).count() === 1,
    `Down moves to the next item (${below}), which becomes the Tab stop`);
  await item('src').click();
  await item('deep').click();
  await item('core.txt').click();
  const code = page.getByRole('region', { name: 'src/deep/core.txt' });
  await code.getByText('needle here', { exact: true }).waitFor();
  check(await code.locator('[title="Changed since the last commit"]').count() === 2, 'the two changed lines are marked in the gutter');
  const crumbs = page.getByRole('navigation', { name: 'Path' });
  check((await crumbs.innerText()).replace(/\s+/g, '') === 'srcdeepcore.txt', 'the path bar shows the folders and the file');

  // Letters typed in the view are its own: `n` (the window's "next that needs you") must not take the window elsewhere.
  const url = page.url();
  await code.focus();
  await page.keyboard.press('n');
  await page.waitForTimeout(300);
  check(page.url() === url && await tree.isVisible(), 'a letter typed in the file view does not trigger the window shortcut');

  await page.keyboard.press('Control+f');
  const find = page.getByRole('searchbox', { name: 'Find in the file' });
  await find.waitFor();
  await find.fill('needle');
  await page.getByText('1 of 1').waitFor();
  check(await code.locator('mark').count() === 1, 'search finds and marks the match');
  await page.keyboard.press('Escape');

  // Syntax colours: a TypeScript file gets the highlighter's classes (loaded on demand, after the plain text is shown).
  await item('app.ts').click();
  const ts = page.getByRole('region', { name: 'src/app.ts' });
  check(await ts.locator('.hljs-string').first().waitFor().then(() => true, () => false) && await ts.locator('.hljs-comment').count() === 1, 'a TypeScript file is shown with syntax colours');
  check((await ts.innerText()).includes('export const greeting = "hello"; // said once'), 'highlighting leaves the text as it is');
  await page.getByRole('button', { name: 'Close app.ts' }).click();
  await item('keep.txt').click();
  const tabs = page.getByRole('tablist', { name: 'Open files' });
  check(await tabs.getByRole('tab').count() === 2, 'each opened file has a tab');
  await page.getByRole('button', { name: 'Close keep.txt' }).click();
  check(await tabs.getByRole('tab').count() === 1 && await code.isVisible(), 'closing a tab shows the one before it');

  await item('big.txt').click();
  const big = page.getByRole('region', { name: 'big.txt' });
  await big.getByText('line 1', { exact: true }).waitFor();
  const drawn = await big.locator('div.flex').count();
  check(drawn < 200, `a 20 000-line file draws only what is near the view (${drawn} rows)`);
  await big.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await big.getByText('line 20000', { exact: true }).waitFor();
  check(true, 'scrolling to the end shows its last line');

  await page.getByRole('button', { name: '2 changed', exact: true }).click();
  const flat = await tree.getByRole('treeitem').allInnerTexts();
  check(flat.length === 2 && flat.some((s) => s.includes('src/deep/core.txt')) && flat.some((s) => s.includes('notes.md')), 'the changed-only list names exactly the changed files');
  await page.getByRole('button', { name: '2 changed', exact: true }).click();
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({ state: 'detached' });

  // In a pane: the agent's files next to it, from the pane's menu.
  await openLayout(page);
  // The presets are picture tiles (menu item radios), as in e2e-layout.
  await page.getByRole('menuitem', { name: 'Two side by side', exact: true }).or(page.getByRole('menuitemradio', { name: 'Two side by side', exact: true })).first().click();
  await page.waitForFunction(() => document.querySelectorAll('[data-pane]').length === 2);
  await page.getByRole('button', { name: /^Pane options/ }).last().click();
  await page.getByRole('menuitem', { name: 'Show…' }).click();
  const shell = page.getByRole('menuitemradio').filter({ hasText: /shell/ }).first();
  await shell.click();
  await page.getByRole('button', { name: /^Pane options/ }).last().click();
  await page.getByRole('menuitem', { name: 'Show…' }).click();
  // Under "This agent" the menu now says "Files" (it was "This agent's files").
  await page.getByRole('menuitemradio', { name: 'Files', exact: true }).click();
  const paneTree = page.getByRole('tree', { name: 'Folders and files' });
  await paneTree.waitFor();
  check(await paneTree.getByRole('treeitem', { name: /^src/ }).waitFor().then(() => true, () => false), `a pane shows ${agentKey}'s files beside its terminal`);

  // F518756: an agent writes the file that is open and adds one. The text, its marks and the folder follow by themselves.
  await paneTree.getByRole('treeitem', { name: /^notes\.md/ }).click();
  const notes = page.getByRole('region', { name: 'notes.md' });
  await notes.getByText('new notes', { exact: true }).waitFor();
  writeFileSync(join(proj, 'notes.md'), 'written on top\nnew notes\n');
  writeFileSync(join(proj, 'later.md'), 'x\n');
  check(await notes.getByText('written on top', { exact: true }).waitFor({ timeout: 30_000 }).then(() => true, () => false), 'an open file follows what is written to it');
  check(await paneTree.getByRole('treeitem', { name: /^later\.md/ }).waitFor().then(() => true, () => false), 'and the folder shows the new file');
  // F518759: Changes keeps what the person reads and says that there is newer. F518757: a file the machine cannot open (its lines are
  // git's to read, so a wrong mode is enough) leaves the others in sight.
  await page.locator('[data-pane]').last().locator('[data-pane-view="changes"]').click();
  const list = page.getByRole('listbox', { name: 'Changed files' });
  await list.getByRole('option').filter({ hasText: 'later.md' }).waitFor();
  const shut = process.platform !== 'win32' && process.getuid?.() !== 0;
  writeFileSync(join(proj, 'src', 'keep.txt'), 'changed and shut\n');
  if (shut) chmodSync(join(proj, 'src', 'keep.txt'), 0);
  const newer = page.locator('[data-changes-newer]');
  check(await newer.waitFor({ timeout: 30_000 }).then(() => true, () => false), 'Changes says that the files changed after they were read');
  check(await list.getByRole('option').filter({ hasText: 'keep.txt' }).count() === 0, 'and leaves the list as it was until asked');
  await newer.getByRole('button').click();
  await list.getByRole('option').filter({ hasText: 'keep.txt' }).waitFor();
  check(await list.getByRole('option').count() === 4 && await newer.count() === 0, 'read again, it lists all four');
  if (shut) check(await page.getByText('could not be opened on its machine').count() === 1, 'and says why one of them has no lines');
  // A wide window can still give Changes only half the space beside an agent.
  const layout = () => list.evaluate(el => {
    const box = el.getBoundingClientRect();
    const code = el.nextElementSibling.nextElementSibling.getBoundingClientRect();
    const selected = el.querySelector('[aria-selected=true]')?.getBoundingClientRect();
    return { stacked: code.top >= box.bottom - 1 && code.width >= box.width - 1,
      visible: selected && selected.top >= box.top - 1 && selected.bottom <= box.bottom + 1,
      active: document.activeElement === el, code: code.width, selected: el.getAttribute('aria-activedescendant') };
  });
  const original = page.viewportSize();
  await page.setViewportSize({ width: 2400, height: 900 });
  await list.focus();
  await list.press('End');
  const wide = await layout();
  check(!wide.stacked && wide.code >= 300, 'a wide pane keeps the list beside the code');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const narrow = await layout();
  check(narrow.stacked && narrow.visible && narrow.active && narrow.selected === wide.selected, 'a narrow pane keeps focus and the selected file above the code');
  await page.keyboard.press('k');
  check((await layout()).selected !== narrow.selected, 'k selects the previous file');
  await page.keyboard.press('j');
  check((await layout()).selected === narrow.selected, 'j selects the next file again');
  await page.setViewportSize(original);
  await page.locator('[data-pane]').last().locator('[data-pane-view="files"]').click();
  await paneTree.waitFor();

  if (shotDir) {
    mkdirSync(shotDir, { recursive: true });
    await paneTree.getByRole('treeitem', { name: /^notes\.md/ }).click();
    for (const theme of ['dark', 'light']) {
      await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
      await page.waitForTimeout(400); // colours fade over 150 ms; a screenshot taken at once mixes both themes
      await page.screenshot({ path: join(shotDir, `e2e-files-pane-${theme}.png`) });
    }
  }
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
