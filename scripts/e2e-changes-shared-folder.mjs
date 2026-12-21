// #1017 on a real node: two agents started one after the other in one folder (no separate workspace). The right panel's Changes
// lists the folder once, labelled as a shared folder, with the same files the review screen shows, also after the window reloads
// (a reload reads the hub's snapshot, where the second agent's registration of the folder once left a count of 0: "All clean").
// Uses only a throw-away project and two shells. See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves both themes.
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { devNull, hostname, tmpdir } from 'node:os';
import { basename, join, sep } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
let failed = false;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`ok   ${message}`); };
const shotDir = process.env.AGORA_SCREENSHOTS;
// The shared folder lies deep, so the panel has to shorten what leads to it on any machine. Beside a long machine name the path takes
// a line of its own, where a short one such as the harness's /tmp/agt-XXXXXX/proj fits whole and is not shortened (CI's runnervm…
// host, t-12169's web-e2e, 0.3.91).
const deep = mkdtempSync(join(tmpdir(), 'agt-'));
const proj = join(deep, 'the-way-to-the-shared-folder-is-long-on-every-machine', 'so-the-changes-panel-has-to-shorten-it', 'proj');
try {
  const machine = hostname();
  mkdirSync(proj, { recursive: true });
  // Before the stack, so not in its scratch home: none of the person's git settings, hooks or templates (`-b` needs git 2.28).
  const gitEnv = { ...process.env, GIT_CONFIG_GLOBAL: devNull, GIT_CONFIG_SYSTEM: devNull, GIT_TEMPLATE_DIR: '',
    GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) {
    execFileSync('git', ['-C', proj, ...a], { env: gitEnv });
  }
  stack = await startStack({ hostname: machine, projects: [proj] });
  const { page, origin, env, errors, run } = stack;
  page.setDefaultTimeout(15_000);
  const git = (...args) => execFileSync('git', ['-C', proj, ...args], { env }).toString();

  mkdirSync(join(proj, 'src'));
  writeFileSync(join(proj, 'README.md'), '# login-fix\n\nThe sign-in service.\n');
  writeFileSync(join(proj, 'src', 'auth.rs'), 'pub fn issue() {}\n');
  git('add', '.');
  git('commit', '-q', '-m', 'files');
  writeFileSync(join(proj, 'README.md'), '# login-fix\n\nThe sign-in service, with short-lived tokens.\n');
  writeFileSync(join(proj, 'src', 'auth.rs'), 'pub fn issue(key: &[u8]) {}\n');
  writeFileSync(join(proj, 'src', 'refresh.rs'), 'pub fn refresh() {}\n');

  const panel = page.locator('#inspector-panel');
  const openChanges = async () => {
    // Home opens its sidebar as the quiet column (ADR-0024 Amendment D, move 2): the panel icon's next click shows the subjects.
    await page.locator('[data-sidebar-switch]').waitFor();
    if (await page.locator('[data-home-quiet]').count()) await page.locator('[data-sidebar-switch]').click();
    const rail = page.locator('.rail__btn[aria-label^="Changes"]').first();
    if (await rail.getAttribute('aria-selected') !== 'true') await rail.click();
    await panel.waitFor();
  };
  const row = panel.getByRole('button', { name: /3 files changed/ });

  run(['agent', 'start', 'shell', '--cwd', proj]);
  await page.goto(`${origin}/#/`);
  await openChanges();
  // The node counts changed files every few seconds.
  await row.waitFor({ timeout: 30_000 });
  check(true, 'one agent: the panel lists the folder with its 3 changed files');

  // The second start registers the folder again; the files did not change.
  run(['agent', 'start', 'shell', '--cwd', proj]);
  await page.waitForTimeout(8_000); // more than one round of the node's Git watcher
  check(await row.count() === 1, 'two agents in one folder: the open window still lists the folder once with 3 changed files');

  await page.reload();
  await openChanges();
  await row.waitFor({ timeout: 30_000 });
  check(await row.count() === 1, 'after a reload (the hub\'s snapshot): the folder is listed once with 3 changed files');
  check((await row.innerText()).includes('Shared folder'), 'the row says the changes belong to the shared folder, not to one agent');
  check(await panel.getByText('All clean').count() === 0, 'the panel does not say All clean');
  // The machine names the folder by its real path: on macOS the temporary folder under /var is /private/var.
  check(await row.getAttribute('title') === `${realpathSync(proj)} · ${machine}`, 'the row\'s tooltip gives the whole path and the machine');
  // The folder's path is long: what leads to it gives way, the folder's name is shown whole inside the panel.
  const name = row.getByText(sep + basename(proj), { exact: true });
  if (shotDir) mkdirSync(shotDir, { recursive: true });
  for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme });
    await page.waitForFunction(t => document.documentElement.dataset.theme === t, theme);
    const size = await name.evaluate(e => {
      const dir = e.previousElementSibling;
      return { shown: e.clientWidth, needed: e.scrollWidth, shortened: dir.scrollWidth > dir.clientWidth };
    });
    const nameBox = await name.boundingBox();
    const area = await panel.boundingBox();
    const count = await row.getByText('3 files changed').boundingBox();
    const inside = box => box && area && box.x >= area.x && box.x + box.width <= area.x + area.width;
    check(size.shortened && inside(nameBox) && size.shown >= size.needed && size.shown > 0,
      `${theme}: the directory gives way and the folder name fits (${size.shown} of ${size.needed} px)`);
    check(inside(count), `${theme}: the file count stays inside the panel`);
    if (shotDir) {
      await page.waitForTimeout(400); // Let the theme transition finish.
      await page.screenshot({ path: join(shotDir, `changes-shared-folder-${theme}.png`) });
    }
  }

  // The review of the folder lists the same files the panel counts.
  await row.click();
  const list = page.getByRole('listbox', { name: 'Changed files' });
  await list.waitFor({ timeout: 30_000 });
  const files = (await list.getByRole('option').allInnerTexts()).map((s) => s.split('\n').filter(Boolean)[1] ?? s);
  check(files.length === 3 && ['README.md', 'auth.rs', 'refresh.rs'].every((n) => files.includes(n)), `the review lists the same 3 files: ${files.join(', ')}`);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await stack?.close();
  rmSync(deep, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
