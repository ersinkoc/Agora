// ADR-0064 Amendment B end to end (t-10726): a machine's Clean up workspaces offers the build output of a selected folder an agent of
// that machine works or worked in, against a real hub and node with a plain shell agent (no coding agent or account is used).
// - The scratch project is a Rust-shaped folder: Cargo.toml and .gitignore (`target/`) committed, and a `target/` of build output.
// - While an agent works in it, the dialog lists it under Folders agents work in as "An agent works there", with nothing to tick.
// - Once that agent is stopped, the dialog offers "target would go" unticked; ticked, Clean build output removes `target/` only: the
//   folder, its committed files and its Git history stay, and the dialog says what was freed.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites and an agora whose node offers workspaces.selected.v1 (AGORA_TEST_BINARY names it).
// AGORA_SCREENSHOTS=<dir> saves the dialog in both themes.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/[⁨⁩]/g, '').replace(/\s+/g, ' ').trim();

let stack;
try {
  stack = await startStack({});
  const { page, run, proj, env, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  // ---- The folder: committed sources, and build output Git ignores.
  writeFileSync(join(proj, 'Cargo.toml'), '[package]\nname = "e2e"\nversion = "0.1.0"\nedition = "2021"\n');
  writeFileSync(join(proj, '.gitignore'), 'target/\n');
  for (const a of [['add', 'Cargo.toml', '.gitignore'], ['commit', '-q', '-m', 'sources']]) execFileSync('git', ['-C', proj, ...a], { env });
  mkdirSync(join(proj, 'target', 'debug'), { recursive: true });
  writeFileSync(join(proj, 'target', 'debug', 'blob'), Buffer.alloc(3 * 1024 * 1024, 7));
  const agent = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!agent, `a shell agent works in the folder (${agent})`);

  // ---- The window: the machine's page, Maintenance.
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await page.getByRole('alertdialog').screenshot({ path: join(shots, `workspace-folders-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  await page.goto(`${origin}/#/`);
  await goPlace(page, 'Machines');
  // The Machines place opens All; its name link opens the machine's page, whose address names it.
  await page.locator('main [data-machine-health-row] [data-machine-page]').first().click();
  await page.waitForFunction(() => /^#\/machines\/[^/]+/.test(location.hash) && !/^#\/machines\/(plans|map)\b/.test(location.hash));
  const machine = await page.evaluate(() => decodeURIComponent(location.hash.split('/')[2] ?? ''));
  const openDialog = async () => {
    await page.evaluate((h) => { window.location.hash = h; }, `#/machines/${encodeURIComponent(machine)}/updates`);
    await page.getByRole('button', { name: 'Clean up workspaces' }).first().click();
    const dialog = page.getByRole('alertdialog');
    await dialog.waitFor();
    return dialog;
  };
  const folders = page.locator('[data-workspace-folders]');

  // ---- In use: listed, said, nothing to tick.
  let dialog = await openDialog();
  const inUse = await folders.waitFor({ timeout: 20000 }).then(() => true, () => false);
  const inUseText = inUse ? flat(await folders.textContent()) : flat(await dialog.textContent());
  check(inUse && inUseText.includes('Folder agents work in (1)') && inUseText.includes('An agent works there')
    && (await folders.locator('input[type=checkbox]').count()) === 0, `while the agent works there, the folder is listed as in use, nothing to tick (${inUseText})`);
  await shoot('in-use');
  await dialog.getByRole('button', { name: 'Keep them' }).click();
  await dialog.waitFor({ state: 'detached' });

  // ---- Stopped: offered unticked; ticked, its build output goes and nothing else.
  run(['agent', 'stop', agent]);
  let offered = false;
  let offerText = '';
  for (let i = 0; i < 20 && !offered; i++) {
    await sleep(500);
    dialog = await openDialog();
    await folders.waitFor({ timeout: 20000 }).catch(() => {});
    offerText = flat(await dialog.textContent());
    offered = (await folders.locator('input[type=checkbox]').count()) === 1;
    if (!offered) { await dialog.getByRole('button', { name: 'Keep them' }).click(); await dialog.waitFor({ state: 'detached' }); }
  }
  check(offered && offerText.includes('target would go'), `once the agent is stopped, the folder's target is offered (${offerText})`);
  const box = folders.locator('input[type=checkbox]');
  check(offered && !(await box.isChecked()), 'the folder is not ticked at first');
  check((await dialog.locator('[data-clean-build]').count()) === 0, 'with nothing ticked there is nothing to clean');
  check((await dialog.getByRole('button', { name: /^Remove/ }).count()) === 0, 'the red removal is not offered for a folder');
  if (offered) await box.check();
  await shoot('offer');
  const clean = dialog.locator('[data-clean-build]');
  check(/frees 3\.\d MB/.test(flat(await clean.textContent().catch(() => ''))), `ticked, Clean build output names what it frees (${flat(await clean.textContent().catch(() => ''))})`);
  await clean.click();
  const done = await dialog.locator('[data-done]').waitFor().then(() => true, () => false);
  check(done && /Done\. 3\.\d MB freed\./.test(flat(await dialog.textContent())), `the dialog says what was freed (${flat(await dialog.textContent())})`);
  check(!existsSync(join(proj, 'target')), 'the build output is gone');
  check(existsSync(join(proj, 'Cargo.toml')) && existsSync(join(proj, '.gitignore')) && existsSync(join(proj, '.git')), 'the folder, its files and its Git history stay');
  const status = execFileSync('git', ['-C', proj, 'status', '--porcelain'], { env }).toString().trim();
  check(status === '', `nothing tracked changed (${status || 'clean'})`);
  check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
} catch (e) {
  console.log(`FAIL ${e?.stack ?? e}`);
  failed++;
} finally {
  await stack?.close();
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-workspace-folders: all checks passed');
process.exit(failed ? 1 : 0);
