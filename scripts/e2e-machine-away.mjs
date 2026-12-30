// t-10920 (0.3.86/0.3.87, t-10753) in a real browser: an agent whose machine is away says so in every view, and each view comes back
// by itself once the machine is there again. Two agents on one machine: a chat agent (agora-fake-agent over ACP) and a shell.
//   1. With the machine there, the chat agent shows its own state, its chat invites writing ("Tell {name} what to do", t-11614)
//      and its prompt box has no waiting line.
//   2. The machine freezes (its node stopped with SIGSTOP, so its link stays open and silent, as a sleeping laptop looks to the hub).
//      Once the window shows it offline: the chat agent says "Machine away", its prompt box says it waits for the machine and keeps
//      what is typed, and its chat no longer invites writing above that line. The shell's head says "Machine away, last seen … ago",
//      and its Terminal and its Conversation (terminal history) both say "Shown when <machine> is back."
//   3. The machine runs again (SIGCONT): without a reload the shell's Terminal and Conversation fill in, and the chat agent's waiting
//      line and "Machine away" go.
// Uses POSIX signals, so Linux and macOS only (Windows reports unsupported with exit 77). Only agora-fake-agent and a shell are used;
// see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes machine-away-e2e-{away,back}.png, and -failed.png on a failure.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { checkA11y, root, startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('UNSUPPORTED e2e-machine-away: Windows has no SIGSTOP/SIGCONT to freeze and resume the node (exit 77).');
  process.exit(77);
}

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
// The hub's silence deadline (`NODE_SILENCE`) and the window's ping deadline, with room for a backoff (as e2e-link-silent).
const NOTICE_MS = 45_000;
// An empty conversation's title (t-11614 F12): "Tell {name} what to do".
const INVITATION = / what to do$/m;
const SHOWN_WHEN = /^Shown when .+ is back\.$/;
const WAITING = /^Waiting for .+ to connect again\. What you type here is kept, and you can send it once it is back\.$/;
// The fake agent beside the `agora` the harness runs (AGORA_TEST_BINARY, else AGORA_PERF_BIN), else the repository's debug build.
const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(bin ? join(bin, '..') : join(root, 'target/debug'), 'agora-fake-agent');
const manifest = `kind = "fake-acp"\ndisplay_name = "fake-acp"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`;

// The pid of the one process whose command line contains `pattern` (a unique temporary path is part of it).
function pidOf(pattern) {
  const out = execFileSync('pgrep', ['-f', '--', pattern]).toString().trim().split('\n').filter(Boolean);
  if (out.length !== 1) throw new Error(`expected one process for ${pattern}, found ${out.length}`);
  return Number(out[0]);
}

let stack;
let node;
let frozen = false;
try {
  stack = await startStack({ hostname: 'laptop-host' });
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  writeFileSync(join(home, 'manifests/fake-acp.toml'), manifest);
  const machine = 'section[data-machine-id="laptop"]';
  const chat = run(['agent', 'start', 'fake-acp', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!chat && !!shell, `a chat agent (${chat}) and a shell (${shell}) started on the laptop`);
  const urlOf = id => `${origin}/#/agent/${encodeURIComponent(`laptop/${id}`)}`;
  const main = page.locator('main');
  // The agent's state stands in the page's header, above `main` (t-16001).
  const pageSays = () => page.locator('body').innerText();
  const view = which => page.locator(`[data-terminal-chat-switch] [data-view="${which}"]`).click();
  const away = page.locator('[data-machine-away]');
  const terminalAway = page.locator('[data-terminal-away]');

  // 1. The machine is there.
  await page.goto(`${origin}/#/`);
  await page.waitForSelector(`${machine}[data-online="true"]`, { timeout: 120_000 });
  await page.goto(urlOf(chat));
  await page.waitForSelector('form textarea', { timeout: 30_000 });
  check(INVITATION.test(await main.innerText()), 'with its machine there, the chat agent\'s chat invites writing');
  check(await away.count() === 0, 'its prompt box has no waiting line');
  check(!(await pageSays()).includes('Machine away'), 'and it does not say its machine is away');

  // 2. The machine freezes.
  node = pidOf(`node run --project ${proj}`);
  process.kill(node, 'SIGSTOP');
  frozen = true;
  await page.goto(`${origin}/#/`);
  const off = await page.waitForSelector(`${machine}[data-online="false"]`, { timeout: NOTICE_MS }).then(() => true, () => false);
  check(off, 'the window shows the frozen laptop offline');
  // F518535: the list beside it says so too, never the last state as if it were now ("Idle · 24 sec").
  const rows = (await page.locator('[data-agent-row]').allInnerTexts()).map((x) => x.replace(/\s+/g, ' '));
  check(rows.length === 2 && rows.every((x) => /Machine away/.test(x) && !/\b(Idle|Working)\b/.test(x)), `each agent's row in the list says it (${rows.join(' | ')})`);
  await page.goto(urlOf(chat));
  await away.waitFor();
  const chatText = await main.innerText();
  check(/Machine away/.test(await pageSays()), 'the chat agent says "Machine away" instead of its last state');
  const line = (await away.innerText()).trim();
  check(WAITING.test(line), `its prompt box says it waits for the machine and keeps what is typed ("${line}")`);
  check(!INVITATION.test(chatText), 'its chat no longer invites writing above the waiting line');
  if (shots) await page.screenshot({ path: join(shots, 'machine-away-e2e-away.png') });
  await checkA11y(page, { include: 'main', label: "a chat agent whose machine is away", themes: ['dark', 'light'] });
  await page.goto(urlOf(shell));
  await page.getByText(/^Machine away/).first().waitFor();
  check(/Machine away, last seen .+ ago/.test(await pageSays()), 'the shell\'s head says "Machine away, last seen … ago"');
  const terminalSays = (await terminalAway.innerText().catch(() => '')).trim();
  check(SHOWN_WHEN.test(terminalSays), `the shell's Terminal says when it is shown ("${terminalSays}")`);
  await checkA11y(page, { include: 'main', label: "a shell whose machine is away (Terminal)", themes: ['dark', 'light'] });
  await view('chat');
  const conversationSays = (await page.getByText(SHOWN_WHEN).first().innerText().catch(() => '')).trim();
  check(conversationSays !== '', `and its Conversation too ("${conversationSays}")`);
  await checkA11y(page, { include: 'main', label: "a shell whose machine is away (Conversation)", themes: ['dark', 'light'] });

  // 3. The machine runs again: every view comes back by itself, without a reload.
  process.kill(node, 'SIGCONT');
  frozen = false;
  const conversationBack = await page.getByText(SHOWN_WHEN).first().waitFor({ state: 'detached', timeout: 120_000 }).then(() => true, () => false);
  check(conversationBack, 'once the machine is back the shell\'s Conversation fills in by itself');
  await view('terminal');
  const terminalBack = await terminalAway.waitFor({ state: 'detached', timeout: 30_000 }).then(() => true, () => false);
  check(terminalBack, 'and its Terminal draws by itself');
  await page.goto(urlOf(chat));
  await page.waitForSelector('form textarea', { timeout: 30_000 });
  const lineGone = await away.waitFor({ state: 'detached', timeout: 30_000 }).then(() => true, () => false);
  check(lineGone, 'the chat agent\'s waiting line is gone');
  check(!(await pageSays()).includes('Machine away'), 'and it no longer says its machine is away');
  check((await page.locator('[data-agent-row]').allInnerTexts()).every((x) => !/Machine away/.test(x)), 'nor does the list');
  if (shots) await page.screenshot({ path: join(shots, 'machine-away-e2e-back.png') });
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'machine-away-e2e-failed.png') }).catch(() => {});
} finally {
  if (frozen && node) { try { process.kill(node, 'SIGCONT'); } catch { /* already gone */ } }
  await stack?.close();
}
process.exit(failed ? 1 : 0);
