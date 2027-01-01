// ADR-0200 layer 1 in a real window (t-12368, after 7def8e20d): a terminal agent's permission prompt is answered from Needs you through
// its waiting hook. A real hub and node (browser-harness.mjs, which trusts this browser's device key); the agent is
// `agora-fake-agent --script` (never a real one) of a test kind whose `PermissionRequest` event asks, as Claude Code's manifest does. Its
// frame runs the hooks file's command for that event as Claude Code would: the real `agora agent ask`, with the tool's input
// (`Bash`, `ls`) on its standard input. What the hook printed is read whole from the agent's log (`AGORA_FAKE_HOOK_LOG`:
// `HOOK[PermissionRequest]:<the first line it printed>`), as crates/agora/tests/hook_ask.rs reads it.
//   P1  the card shows on Home with the command, Allow and Deny, and no Allow always; Allow (signed by this browser) prints exactly the
//       allow object, and the card goes;
//   P2  Deny prints exactly the deny object, with the English line;
//   P3  a key typed into the agent's terminal first closes the card, and the hook prints nothing (the tool's own dialog decides);
//   P4  a card stays open past a minute and across a reload of the window, and Allow still answers it;
//   P5  on a phone (390×844) the card is in the phone's list and Allow answers it.
// E2E_RED=1 runs it against kinds whose `PermissionRequest` does not ask (the hooks before layer 1): P1 must fail, as no card comes.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-permission-ask.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   AGORA_SCREENSHOTS=<dir> saves the card on Home and on the phone in both themes)
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const red = process.env.E2E_RED === '1';
// The hook command the node writes is a POSIX one; on Windows Claude Code runs it through Git Bash, which this rig does not set up.
if (process.platform === 'win32') {
  console.log('SKIP e2e-permission-ask: the hook command needs sh (POSIX hook commands)');
  process.exit(0);
}

// The fake agent beside the agora under test, as browser-harness.mjs takes it.
const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);

// The whole printed lines, as hook_ask.rs has them (serde_json's sorted keys).
const ALLOW = 'HOOK[PermissionRequest]:{"hookSpecificOutput":{"decision":{"behavior":"allow"},"hookEventName":"PermissionRequest"}}';
const DENY = 'HOOK[PermissionRequest]:{"hookSpecificOutput":{"decision":{"behavior":"deny","message":"The person denied this tool use. Do not try it again another way; ask the person what to do instead."},"hookEventName":"PermissionRequest"}}';
const NOTHING = 'HOOK[PermissionRequest]:';

const CASES = ['allow', 'deny', 'key', 'long', 'phone'];
const dir = mkdtempSync(join(tmpdir(), 'agora-ask-'));
const logOf = (name) => join(dir, `hook-${name}.log`);
const q = JSON.stringify;
// One kind per case, each with a session id of its own (decision 6 refuses a question that names another agent's conversation). Its
// first frame runs the hook at once, so the agent is blocked on its question until the hook ends.
const manifests = Object.fromEntries(CASES.map((name) => {
  const input = q({ session_id: `ask-${name}`, tool_name: 'Bash', tool_input: { command: 'ls' } });
  const script = join(dir, `script-${name}.toml`);
  // Then `PostToolUse`, as the tool sends once its question is over, so the agent reads as working again.
  const frames = `[[frame]]\ntext = "ready"\nhook = "PermissionRequest"\nhook_input = ${q(input)}\n`
    + `[[frame]]\ntext = "after"\nclear = false\nhook = "PostToolUse"\nhook_input = ${q(input)}\n[[frame]]\ntext = "done"\nclear = false\ndelay_ms = 300000\n`;
  return [`ask-${name}.toml`, { script, frames, toml: `kind = "ask-${name}"\ndisplay_name = "Ask ${name}"\nversion = "1"\nmin_engine = 49\n`
    + `[process]\nlaunch = ${q([fake, '--script', script])}\n[process.env]\nAGORA_FAKE_HOOK_LOG = ${q(logOf(name))}\nAGORA_LANG = "en"\n`
    + `[hooks]\nformat = "claude_settings_json"\nflag = ["--settings", "{hooks_file}"]\nsession = "session_id"\n${red ? '' : 'ask_max_s = 180\n'}`
    + `[[hooks.event]]\nname = "PermissionRequest"\nstate = "blocked"\n${red ? '' : 'ask = "permission"\n'}`
    + `[[hooks.event]]\nname = "PostToolUse"\nstate = "working"\n${red ? '' : 'ask = "end"\n'}`
    + `[[hooks.event]]\nname = "Stop"\nstate = "idle"\n${red ? '' : 'ask = "end"\n'}`
    + `[[rules]]\nid = "never"\nstate = "working"\npriority = 1\nregion = "bottom_lines(2)"\ncontains = "NEVER-ON-SCREEN"\n` }];
}));
// Written before the node starts, as the manifests are.
for (const { script, frames } of Object.values(manifests)) writeFileSync(script, frames);

/** The line the hook printed for `name`'s agent, once it printed. */
const hookLine = (name) => (existsSync(logOf(name)) ? readFileSync(logOf(name), 'utf8') : '').split('\n')
  .find((l) => l.startsWith('HOOK[PermissionRequest]:'));
const waitHook = async (page, name, within = 30000) => {
  const until = Date.now() + within;
  while (Date.now() < until) {
    const line = hookLine(name);
    if (line !== undefined) return line;
    await page.waitForTimeout(100);
  }
  return undefined;
};

let stack;
try {
  stack = await startStack({ hostname: 'laptop', manifests: Object.fromEntries(Object.entries(manifests).map(([f, m]) => [f, m.toml])) });
  const { page, run, proj, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  const start = (name) => run(['agent', 'start', `ask-${name}`, '--cwd', proj]).match(/agent-\d+/)?.[0];
  const home = async () => {
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Home');
  };
  // T44: an answer button does nothing for its dwell after it is drawn (aria-disabled meanwhile); wait it out, as a person reading does.
  const ready = (scope, name) => scope.locator('button:not([aria-disabled])', { hasText: new RegExp(`^${name}$`) }).locator('visible=true').first();
  const button = (scope, name) => scope.getByRole('button', { name, exact: true }).locator('visible=true');
  // The card of one agent: the request whose text names `ls` (every case asks for it), on Home.
  const cardShown = async (scope, within = 30000) => {
    try { await ready(scope, 'Allow').waitFor({ timeout: within }); return true; } catch { return false; }
  };
  const gone = async (scope) => {
    try { await button(scope, 'Allow').first().waitFor({ state: 'detached', timeout: 15000 }); return true; } catch { return (await button(scope, 'Allow').count()) === 0; }
  };
  const themes = async (name) => {
    if (!shots) return;
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `permission-ask-${name}-${scheme}.png`) });
    }
    await page.emulateMedia({ colorScheme: 'light' });
  };

  // P1: Allow.
  await home();
  const a1 = start('allow');
  check(!!a1, 'P1 the asking agent starts');
  const shown = await cardShown(page);
  check(shown, 'P1 the agent\'s permission prompt shows on Home as a card with Allow');
  if (!shown) throw new Error(red ? 'no card (E2E_RED: the hooks do not ask)' : 'no card came');
  const text = await page.locator('main').innerText();
  check(/\bls\b/.test(text) && (await button(page, 'Deny').count()) > 0 && (await button(page, /^Allow always/).count()) === 0,
    'P1 the card shows the command, Deny beside Allow, and no Allow always');
  await themes('home');
  await pressAnswer(ready(page, 'Allow'));
  check(await waitHook(page, 'allow') === ALLOW, `P1 Allow prints exactly the allow object (${hookLine('allow')})`);
  check(await gone(page), 'P1 the card goes once answered');

  // P2: Deny.
  start('deny');
  check(await cardShown(page), 'P2 the next prompt shows');
  await pressAnswer(ready(page, 'Deny'));
  check(await waitHook(page, 'deny') === DENY, `P2 Deny prints exactly the deny object (${hookLine('deny')})`);
  check(await gone(page), 'P2 the card goes once answered');

  // P3: a key in the agent's terminal first.
  const a3 = start('key');
  check(await cardShown(page), 'P3 the prompt shows');
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${a3}`)}`);
  await page.locator('.xterm-rows').getByText('ready').first().waitFor();
  // The window's attention dialog asks over the agent's page; the person puts it off and answers in the terminal instead.
  const later = page.locator('.attention-card').getByRole('button', { name: 'Later', exact: true });
  if (await later.waitFor({ timeout: 5000 }).then(() => true, () => false)) await later.click();
  await page.locator('.attention-card').waitFor({ state: 'hidden' });
  await page.focus('.xterm-helper-textarea');
  await page.keyboard.press('2');
  check(await waitHook(page, 'key') === NOTHING, `P3 a key typed in the terminal first: the hook prints nothing (${hookLine('key')})`);
  await home();
  check((await button(page, 'Allow').count()) === 0, 'P3 and the card is closed');

  // P4: a minute and a reload.
  start('long');
  check(await cardShown(page), 'P4 the prompt shows');
  await page.waitForTimeout(65000);
  check(hookLine('long') === undefined && (await button(page, 'Allow').count()) > 0, 'P4 after 65 s the card is still open and the hook still waits');
  await page.reload();
  await goPlace(page, 'Home');
  check(await cardShown(page), 'P4 after a reload the card is shown again');
  await pressAnswer(ready(page, 'Allow'));
  check(await waitHook(page, 'long') === ALLOW, `P4 Allow after a minute and a reload prints the allow object (${hookLine('long')})`);

  // P5: the phone.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/`);
  await page.waitForSelector('.phone');
  start('phone');
  const phone = page.locator('.phone');
  check(await cardShown(phone), 'P5 on a phone the prompt is in the list with Allow');
  await themes('phone');
  await pressAnswer(ready(phone, 'Allow'));
  check(await waitHook(page, 'phone') === ALLOW, `P5 Allow on the phone prints the allow object (${hookLine('phone')})`);
  check(await gone(phone), 'P5 the card leaves the phone\'s list');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'permission-ask-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
  rmSync(dir, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
