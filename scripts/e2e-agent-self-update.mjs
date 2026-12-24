// t-6789 (ADR-0166): an agent's own updater from the owner's window, against a real hub and node, with stand-ins for the programs
// (shell scripts named `claude` and `codex` in a folder of this run's own, first on PATH): no real agent is ever run or updated.
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/e2e-agent-self-update.mjs
// AGORA_SCREENSHOTS=<dir> also saves the plan, the end and the list in both themes.
import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const shims = mkdtempSync(join(tmpdir(), 'agt-shim-'));
const shim = (name, first, next, banner) => {
  writeFileSync(join(shims, `${name}.ver`), `${first}\n`);
  writeFileSync(join(shims, name), `#!/bin/sh
d="$(cd "$(dirname "$0")" && pwd)"
case "$1" in
  --version) echo "${banner.replace('@', '$(cat "$d/' + name + '.ver")')}" ;;
  update) echo "$@" >> "$d/${name}.calls"; echo "Checking for updates..."; echo "${next}" > "$d/${name}.ver"; echo "installed ${next}" ;;
  *) echo "stand-in for ${name}: $@" >&2; exit 64 ;;
esac
`);
  chmodSync(join(shims, name), 0o755);
};
shim('claude', '2.1.340', '2.1.341', '@ (Claude Code)');
shim('codex', '0.176.0', '0.177.1', 'codex-cli @');
// A program that is on PATH but whose kind declares no updater: its row must not be listed.
shim('noupd', '1.0.0', '1.0.1', 'noupd @');
process.env.PATH = `${shims}:${process.env.PATH}`;

let stack;
try {
  // The shipped kinds as they are: the harness would close them off from any program, and here the stand-ins above answer for them.
  const manifests = Object.fromEntries(['claude-code', 'codex'].map((kind) => [`${kind}.toml`, readFileSync(new URL(`../manifests/agents/${kind}.toml`, import.meta.url), 'utf8')]));
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY, manifests, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, home, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests', 'noupd.toml'), 'kind = "noupd"\ndisplay_name = "No Updater"\nversion = "1"\nmin_engine = 3\n[process]\nlaunch = ["noupd"]\n');
  // A machine's Updates tab in the Machines place (S3).
  await page.goto(`${origin}/#/machines/laptop/updates`);
  await page.reload();
  const card = page.locator('[data-machine-agent-updates]').first();
  await card.waitFor();
  await card.locator('.install-row').first().waitFor();
  const text = await card.innerText();
  console.log('LIST:', JSON.stringify(text));
  assert.match(text, /Claude Code/);
  assert.match(text, /Codex/);
  assert.doesNotMatch(text, /No Updater/);
  console.log('self update list ok');
  const shots = process.env.AGORA_SCREENSHOTS;
  if (shots) mkdirSync(shots, { recursive: true });
  const dialog = page.locator('.install-dialog');
  const cases = [['Claude Code', 'claude', '2.1.340', '2.1.341'], ['Codex', 'codex', '0.176.0', '0.177.1']];
  const rowFor = (name) => card.locator('.install-row', { hasText: name });
  // Each real kind is updated only after its plan is read: the program must be this run's stand-in, never the machine's own.
  for (const [name, prog, from, to] of cases) {
    const row = rowFor(name);
    await row.getByText(`Installed version ${from}`).waitFor();
    await row.getByRole('button', { name: /^Update$/ }).click();
    await dialog.waitFor();
    await dialog.getByText(shims, { exact: false }).first().waitFor();
    const plan = await dialog.innerText();
    console.log('PLAN', name, JSON.stringify(plan));
    assert.ok(plan.includes(join(shims, prog)), `${name}: the plan names the stand-in`);
    assert.ok(plan.includes(from), `${name}: the plan shows version ${from}`);
    if (shots) for (const theme of ['dark', 'light']) { await page.emulateMedia({ colorScheme: theme }); await page.screenshot({ path: join(shots, `self-update-plan-${prog}-${theme}.png`) }); }
    await dialog.getByRole('button', { name: /^Update$/ }).click();
    await page.getByText(new RegExp(`Updated ${name} from ${from.replace(/\./g, '\\.')} to ${to.replace(/\./g, '\\.')}`)).waitFor();
    console.log('END', name, JSON.stringify(await dialog.innerText()));
    if (shots) for (const theme of ['dark', 'light']) { await page.emulateMedia({ colorScheme: theme }); await page.screenshot({ path: join(shots, `self-update-done-${prog}-${theme}.png`) }); }
    assert.equal(readFileSync(join(shims, `${prog}.calls`), 'utf8').trim(), 'update');
    await page.keyboard.press('Escape');
  }
  await page.reload();
  for (const [name, , from, to] of cases) {
    const row = rowFor(name);
    await row.getByText(`Installed version ${to}`).waitFor();
    await row.getByText(/^Last updated:\s+.+\s+·/).filter({ hasText: `${from} → ${to}` }).waitFor();
  }
  if (shots) for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme });
    await card.screenshot({ path: join(shots, `machine-agent-versions-${theme}.png`) });
  }
  console.log('self update run and machine version history ok');
} finally {
  await stack?.close();
  rmSync(shims, { recursive: true, force: true });
}
