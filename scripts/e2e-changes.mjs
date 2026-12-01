// The review screen (docs/ux/review.md) on a real node: a workspace with a changed, a deleted, a renamed, a binary and a new file,
// opened from the workspace's row in the Changes panel. Checks the file list and its filters, one file at a time, unchanged lines shown from
// the file as it is now (and refused once the file changed), side by side, keys, and reading the changes again.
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
  const { page, origin, proj, env, errors, start } = stack;
  page.setDefaultTimeout(15_000);
  const git = (...args) => execFileSync('git', ['-C', proj, ...args], { env }).toString();
  const lines = (n, edit = {}) => `${Array.from({ length: n }, (_, i) => edit[i + 1] ?? `line ${i + 1}`).join('\n')}\n`;

  mkdirSync(join(proj, 'src'));
  writeFileSync(join(proj, 'src', 'app.txt'), lines(40));
  writeFileSync(join(proj, 'gone.txt'), 'bye\n');
  writeFileSync(join(proj, 'old name.txt'), 'kept as it is\n');
  writeFileSync(join(proj, 'before.txt'), lines(30));
  // A name that is also a member of every JavaScript object: the view must treat it as any other file.
  writeFileSync(join(proj, 'constructor'), lines(30));
  writeFileSync(join(proj, 'trojan.ts'), 'let ok = true;\n');
  git('add', '.');
  git('commit', '-q', '-m', 'files');
  writeFileSync(join(proj, 'src', 'app.txt'), lines(40, { 3: 'line three', 30: 'line thirty' }));
  git('rm', '-q', 'gone.txt');
  git('mv', 'old name.txt', 'new name.txt');
  git('mv', 'before.txt', 'after.txt');
  writeFileSync(join(proj, 'after.txt'), lines(30, { 2: 'second', 28: 'twenty-eighth' })); // renamed and edited
  writeFileSync(join(proj, 'constructor'), lines(30, { 2: 'built two', 27: 'built twenty-seven' }));
  writeFileSync(join(proj, 'notes.md'), '# notes\n\nwritten by the agent\n');
  // t-583 W001: a change whose direction-changing characters make it read differently from what it does ("Trojan Source").
  writeFileSync(join(proj, 'trojan.ts'), 'if (access_level != "user\u202e \u2066// Check if admin\u2069 \u2066") {\n');
  writeFileSync(join(proj, 'blob.bin'), Buffer.from([0, 1, 2, 3, 0, 255]));

  await start('Shell');
  await page.goto(`${origin}/#/`);
  // The node counts changed files every few seconds; the chip appears with the count. The review opens from the workspace's row in the
  // Changes panel (the rail's Changes tab).
  await page.getByRole('button', { name: /\d+ files changed/ }).first().waitFor({ timeout: 30_000 });
  await page.getByRole('tab', { name: /^Changes, \d+/ }).click();
  await page.getByRole('tabpanel').getByRole('button', { name: /\d+ files changed/ }).first().click();
  const list = page.getByRole('listbox', { name: 'Changed files' });
  await list.waitFor();
  const names = async () => (await list.getByRole('option').allInnerTexts()).map((s) => s.split('\n').filter(Boolean)[1] ?? s);
  const shown = await names();
  check(['after.txt', 'app.txt', 'blob.bin', 'constructor', 'gone.txt', 'new name.txt', 'notes.md'].every((n) => shown.includes(n)), `every changed file is listed: ${shown.join(', ')}`);

  const filter = (name) => page.getByRole('radiogroup', { name: 'Show' }).getByRole('radio', { name: new RegExp(`^${name}`) });
  await filter('Deleted').click();
  check(JSON.stringify(await names()) === JSON.stringify(['gone.txt']), 'the Deleted filter shows only the deleted file');
  await filter('Renamed').click();
  check(JSON.stringify(await names()) === JSON.stringify(['after.txt', 'new name.txt']), 'a rename is one file, not a delete and an add');
  await filter('All').click();
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('app');
  check(JSON.stringify(await names()) === JSON.stringify(['app.txt']), 'the name filter narrows the list');
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('');

  await list.getByRole('option', { name: /app\.txt/ }).click();
  const body = page.locator('[data-wrap]');
  await page.getByText('line three', { exact: true }).waitFor();
  check(await page.getByText('line thirty', { exact: true }).isVisible(), 'one file shows both of its hunks');
  check(!(await body.innerText()).includes('line 15'), 'the unchanged lines between hunks are folded');
  // The file changes after the changes were read: its unchanged lines no longer belong to this diff, so they are not shown.
  writeFileSync(join(proj, 'src', 'app.txt'), lines(40, { 3: 'line three', 20: 'edited later', 30: 'line thirty' }));
  await page.getByRole('button', { name: /^Show \d+ unchanged lines$/ }).first().click();
  await page.getByText(/The file has changed since these changes were read/).waitFor();
  check(true, 'unchanged lines are refused once the file changed after the changes were read');
  await page.getByRole('button', { name: 'Read the changes again' }).click();
  await page.getByText('edited later', { exact: true }).waitFor();
  check(true, 'reading the changes again shows the new change');

  const gap = page.getByRole('button', { name: /^Show \d+ unchanged lines$/ }).first();
  const gapText = await gap.innerText();
  await gap.click();
  await page.getByText('line 15', { exact: true }).waitFor();
  check(true, `"${gapText.replace('⋯', '').trim()}" shows them from the file as it is now`);
  const row15 = body.locator('div.grid', { hasText: /^1515line 15$/ });
  check(await row15.count() === 1, 'an unfolded line is numbered on both sides');
  await page.getByRole('button', { name: 'Whole file', exact: true }).click();
  await page.getByText('line 25', { exact: true }).waitFor();
  check(!(await body.innerText()).includes('@@'), 'Whole file shows the file as one run, without hunk headings');
  await page.getByRole('button', { name: 'Whole file', exact: true }).click();

  await page.getByRole('radio', { name: 'Side by side' }).click();
  const pair = body.locator('div.grid').filter({ hasText: 'line three' });
  check((await pair.innerText()).includes('line 3') && (await pair.innerText()).includes('line three'), 'side by side puts the old and the new line in one row');
  await page.getByRole('radio', { name: 'Unified' }).click();

  await list.getByRole('option', { name: /notes\.md/ }).click();
  await page.getByText('written by the agent', { exact: true }).waitFor();
  check(true, 'a new file the agent has not added to git is shown as added');
  await list.getByRole('option', { name: /blob\.bin/ }).click();
  await page.getByText('This file is not text, so its changes are not shown.').waitFor();
  check(true, 'a binary file is named but not shown');
  await list.getByRole('option', { name: /new name\.txt/ }).click();
  await page.getByText('Only the name or the permissions of this file changed.').waitFor();
  check(await page.getByText('was old name.txt').isVisible(), 'a rename shows the old name');
  // Renamed and edited: its unchanged lines come from the file under its new name, without a false "changed since".
  await list.getByRole('option', { name: /after\.txt/ }).click();
  await page.getByText('twenty-eighth', { exact: true }).waitFor();
  await page.getByRole('button', { name: /^Show \d+ unchanged lines$/ }).first().click();
  await page.getByText('line 15', { exact: true }).waitFor();
  check(!(await page.getByText(/The file has changed since/).count()), 'a renamed and edited file shows its unchanged lines');

  // A file named `constructor`: listed, opened, its unchanged lines shown, the whole file shown.
  await list.getByRole('option', { name: /constructor/ }).click();
  await page.getByText('built twenty-seven', { exact: true }).waitFor();
  await page.getByRole('button', { name: /^Show \d+ unchanged lines$/ }).first().click();
  await page.getByText('line 15', { exact: true }).waitFor();
  await page.getByRole('button', { name: 'Whole file', exact: true }).click();
  await page.getByText('line 29', { exact: true }).waitFor();
  check(!(await body.innerText()).includes('@@'), 'a file named constructor opens, unfolds and shows whole like any other');
  await page.getByRole('button', { name: 'Whole file', exact: true }).click();

  // W001: the direction-changing characters are drawn as escapes, and the file says it holds some.
  await list.getByRole('option', { name: /trojan\.ts/ }).click();
  await page.getByText(/This file contains hidden or direction-changing characters/).waitFor();
  const trojan = await body.innerText();
  check(trojan.includes('\\u{202e}') && !trojan.includes('\u202e') && !trojan.includes('\u2066'),
    'a change with direction-changing characters shows them as escapes, with a note');

  // Keys: j and k move through the list in its order (top folder first, then src/).
  await list.focus();
  await page.keyboard.press('Home');
  const before = await list.getAttribute('aria-activedescendant');
  await page.keyboard.press('j');
  const after = await list.getAttribute('aria-activedescendant');
  check(before !== after && !!after, 'j moves to the next file');
  await page.keyboard.press('k');
  check(await list.getAttribute('aria-activedescendant') === before, 'k moves back');

  await list.getByRole('option', { name: /app\.txt/ }).click();
  await page.getByText('edited later', { exact: true }).waitFor();

  // Closing the folder of the selected file leaves no reference to its hidden row; a key that reaches it opens the folder again.
  const folder = list.getByRole('button', { name: 'src', exact: true });
  await folder.click();
  check(await folder.getAttribute('aria-expanded') === 'false' && !(await list.getAttribute('aria-activedescendant')),
    'closing the selected file\'s folder leaves the list pointing at no hidden row');
  await list.focus();
  await page.keyboard.press('End');
  const active = await list.getAttribute('aria-activedescendant');
  check(await folder.getAttribute('aria-expanded') === 'true' && !!active && await page.locator(`[id="${active}"]`).isVisible(),
    'End reaches app.txt in the closed folder: the folder opens and the row is shown');

  if (shotDir) {
    mkdirSync(shotDir, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
      await page.waitForTimeout(400); // colours fade over 150 ms; a screenshot taken at once mixes both themes
      await page.screenshot({ path: join(shotDir, `e2e-changes-${theme}.png`) });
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
