// ADR-0090 in a real browser: the fake ACP agent (agora-fake-agent --acp with config options and commands) through the bridge, the node and the
// hub. Thinking, one row per tool call that changes in place (with a status mark), a plan with step status, the agent's own settings as menus,
// the "/" menu, Stop turn (the agent stays), a queued prompt and dropping the queue, and a permission record that follows the user's answer.
// Only agora-fake-agent is used. See browser-harness.mjs for prerequisites.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
// Beside the agora the harness runs (AGORA_PERF_BIN names another build), as browser-harness.mjs takes it.
const fake = join(dirname(process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
// The bridge starts the agent with a cleared environment, so the fake's switches go through a shell that sets them.
const acp = (kind, vars) => {
  const set = Object.entries(vars).map(([k, v]) => process.platform === 'win32' ? `set ${k}=${v}&&` : `${k}=${v}`).join(' ');
  const argv = process.platform === 'win32'
    ? ['C:\\Windows\\System32\\cmd.exe', '/d', '/c', `${set} ${fake} --acp`]
    : ['/bin/sh', '-c', `${set} exec '${fake}' --acp`];
  return `kind = "${kind}"\ndisplay_name = "${kind}"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify(argv)} }\n`;
};

let stack;
try {
  stack = await startStack();
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests/fake-rich.toml'), acp('fake-rich', { AGORA_FAKE_ACP_CONFIG: '1' }));
  const agent = run(['agent', 'start', 'fake-rich', '--cwd', proj]).match(/agent-\d+/)?.[0];
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  await page.waitForSelector('form textarea', { timeout: 30000 });
  // The window may draw the screen again once more after it opens (the agent's settings arrive): type when the box keeps what is typed.
  const say = async text => {
    for (let i = 0; i < 5; i++) {
      await page.fill('form textarea', text);
      await page.waitForTimeout(400);
      if ((await page.inputValue('form textarea')) === text) break;
    }
    await page.click('button:has-text("Send")');
  };
  const stopTurn = page.locator('button[title^="Ends this turn"]');
  const gone = (locator, ms = 15000) => locator.waitFor({ state: 'detached', timeout: ms }).then(() => true, () => false);

  // The agent's settings and commands reach a window that opened after the agent did (the hub replays them after its snapshot).
  await page.waitForSelector('form button[aria-label*="ffort: "]', { timeout: 30000 });
  check((await page.locator('button[aria-label^="Mode:"]').count()) === 1, 'the mode is one menu, not the older picker as well as the setting');
  await page.fill('form textarea', '/');
  await page.waitForSelector('[role=listbox] [data-slash-option]');
  check((await page.locator('[data-slash-option]').count()) >= 2, 'the "/" menu lists the commands the agent offers');
  await page.keyboard.press('Escape');
  await page.fill('form textarea', '');

  // t-16001: "@" completes a file's name from the agent's folder on its machine, folder by folder; a private file is not offered, and what
  // goes in the box is text. Enter takes the row and sends nothing.
  mkdirSync(join(proj, 'atdir', 'inner'), { recursive: true });
  writeFileSync(join(proj, 'atdir', 'at total.ts'), 'x');
  writeFileSync(join(proj, 'atdir', '.env'), 'KEY=1');
  await page.locator('form textarea').pressSequentially('look at @atd');
  await page.waitForSelector('[data-file-menu] [data-file-option]');
  await page.keyboard.press('Enter');
  check((await page.inputValue('form textarea')) === 'look at @atdir/', 'choosing a folder goes on inside it');
  await page.waitForSelector('[data-file-option]:has-text("at total.ts")');
  await page.keyboard.type('.e');
  await page.waitForSelector('[data-file-menu]', { state: 'detached' });
  check(true, 'a file its machine keeps private is not offered');
  await page.keyboard.press('Backspace');
  await page.keyboard.press('Backspace');
  await page.locator('[data-file-option]:has-text("at total.ts")').click();
  check((await page.inputValue('form textarea')) === 'look at @"atdir/at total.ts" ', 'choosing a file puts its name in the box, in quotes when it holds a space');
  check((await page.locator('[role=log] [data-user-message]').count()) === 0, 'and nothing was sent');
  if (process.env.AGORA_SCREENSHOTS) {
    // The menu and the box only: the page around them names this machine.
    for (const d of ['docs', 'src', 'my notes']) mkdirSync(join(proj, d), { recursive: true });
    for (const f of ['README.md', 'package.json', 'tsconfig.json']) writeFileSync(join(proj, f), 'x');
    for (const colorScheme of ['dark', 'light']) for (const width of [1440, 390]) {
      await page.emulateMedia({ colorScheme });
      await page.setViewportSize({ width, height: 900 });
      await page.fill('form textarea', '');
      await page.locator('form textarea').pressSequentially('look at @');
      await page.waitForSelector('[data-file-option]:has-text("package.json")');
      const [menu, box] = [await page.locator('[data-file-menu]').boundingBox(), await page.locator('form:has(textarea)').boundingBox()];
      await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `chat-file-menu-${colorScheme}-${width}.png`), animations: 'disabled',
        clip: { x: box.x - 6, y: menu.y - 6, width: box.width + 12, height: box.y + box.height - menu.y + 12 } });
    }
    await page.setViewportSize({ width: 1440, height: 900 });
  }
  await page.fill('form textarea', '');

  // t-11614: a composer narrower than 380 px (a phone) holds the same settings as one chip, whose menu has the same menus; wide again, the row.
  await page.setViewportSize({ width: 390, height: 844 });
  const one = page.locator('[data-session-compact] button[aria-label^="Session settings:"]');
  check(await one.waitFor({ timeout: 10000 }).then(() => true, () => false) && (await page.locator('form button[aria-label^="Model"], form button[aria-label^="Effort"]').count()) === 0, 'a narrow composer has one "Session settings" chip, no row of chips');
  await one.click();
  check((await page.locator('[role=menu] [role=menuitem]', { hasText: 'Effort' }).count()) === 1, 'its menu holds the Effort menu');
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForSelector('form button[aria-label*="ffort: "]');

  // Choosing an effort sends AgentSetConfig; the agent's answer is the new current value.
  await page.click('form button[aria-label*="ffort: "]');
  await page.locator('[role=menu] [role=menuitemradio]', { hasText: 'High' }).click();
  check(await page.waitForFunction(() => /High$/.test(document.querySelector('form button[aria-label*="ffort: "]')?.getAttribute('aria-label') ?? ''), null, { timeout: 15000 }).then(() => true, () => false), 'choosing an effort changes it');

  // One turn with thinking, a call that changes in place, and a plan with step status.
  await say('rich');
  // Wait for what only the finished turn shows: `text=done` also matched the plan header's "0 of 2 done", drawn with the plan's first update
  // (a race mac lost on macOS: the check below then read "0 of 2 done").
  await page.waitForFunction(() => document.querySelector('[data-plan] [data-status=completed]') && document.querySelector('[data-steps] [data-status=completed]'), null, { timeout: 30000 });
  check((await page.locator('[data-thought]').count()) === 1, 'thinking is one step of the work line');
  check((await page.locator('[data-steps]').count()) === 1 && (await page.locator('[data-steps] details, [data-steps] [data-status]').count()) === 1, 'a call that changed three times is one row');
  check((await page.locator('[data-steps] [data-status=completed]').count()) === 1, 'and reads as done');
  check((await page.locator('[data-plan] [data-status=completed]').count()) === 1 && (await page.locator('[data-plan] [aria-current=step]').count()) === 1, 'the plan ticks a done step and marks the one in hand');

  // A turn that runs: Stop turn is offered; a prompt sent meanwhile waits; dropping the queue asks first.
  await say('slow');
  await stopTurn.waitFor();
  check(true, 'Stop turn is offered while the agent works');
  await say('hold');
  await page.waitForSelector('[data-queue]');
  check(/1 queued/.test(await page.locator('[data-queue]').innerText()), 'a prompt sent during the turn shows "1 queued"');
  await page.click('[data-queue] >> text=Drop the queue');
  await page.waitForSelector('[role=alertdialog]');
  check(/also stops the agent/.test(await page.locator('[role=alertdialog]').innerText()), 'dropping asks first and says it also stops the turn');
  await page.click('button:has-text("Drop and stop the turn")');
  check(await gone(page.locator('[data-queue]')), 'the queue goes');
  check(await gone(stopTurn), 'and the turn ended');
  check((await page.getByText('Not sent', { exact: true }).count()) === 1, 'the dropped prompt reads "Not sent"');

  // Stop turn alone ends the turn and leaves the agent alive.
  await say('slow');
  await stopTurn.waitFor();
  await stopTurn.click();
  check(await gone(stopTurn), 'Stop turn ends the turn');
  check(await page.locator('form textarea').isEnabled(), 'the agent stays and takes another message');

  // #908 (RM-44): two prompts wait behind a running call, then Stop turn. The call stops spinning and reads "Stopped", the composer no
  // longer says it waits, and the two queued prompts are sent in order, each answered in its own reply under its own message.
  await say('slow');
  await stopTurn.waitFor();
  await say('queued one');
  await page.waitForSelector('[data-queue]');
  await say('queued two');
  await page.waitForFunction(() => /2 queued/.test(document.querySelector('[data-queue]')?.textContent ?? ''));
  check(await page.getByText('Waiting for this turn to end.').count() === 1, 'the composer says the prompt waits for the turn');
  await stopTurn.click();
  check(await gone(page.locator('[data-queue]')), 'the queued prompts are sent');
  // What each message and reply says, in the order drawn, without the words only a screen reader hears.
  const said = () => page.evaluate(() => [...document.querySelectorAll('[data-role=user] > div:first-child, [data-role=agent] > div.grid')].map(e => {
    const c = e.cloneNode(true);
    c.querySelectorAll('.sr-only').forEach(s => s.remove());
    return `${e.closest('[data-role]').dataset.role}:${c.textContent.trim()}`;
  }));
  // A wait that runs out fails the script with what it waited for.
  const waited = (what, p) => p.catch((e) => { throw new Error(`waiting for ${what}: ${e.message}`); });
  await waited('the answer to "queued two"', page.waitForFunction(() => /queued two/.test([...document.querySelectorAll('[data-role=agent]')].pop()?.textContent ?? ''), null, { timeout: 15000 }));
  check(await gone(stopTurn), 'and the agent is idle');
  // "Stopped" shows once the agent has been out of its turn for a moment (the call's last update may still be on its way).
  await waited('a call that reads "Stopped"', page.locator('[data-steps] [role=img][aria-label="Stopped"]').first().waitFor({ state: 'attached', timeout: 10000 }));
  check((await page.locator('[role=img][aria-label="Running"]').count()) === 0, 'no call is still shown running after Stop turn');
  check((await page.locator('[data-steps] [role=img][aria-label="Stopped"]').count()) >= 1, 'the stopped call reads "Stopped"');
  check((await page.getByText('Waiting for this turn to end.').count()) === 0, 'the composer no longer says it waits for the turn');
  const order = (await said()).filter(s => /queued (one|two)/.test(s));
  check(!order.some(s => /queued one\s*queued two/.test(s)), `the two answers are not glued into one reply (${JSON.stringify(order)})`);
  check(JSON.stringify(order.slice(-4)) === JSON.stringify(['user:queued one', 'agent:queued one', 'user:queued two', 'agent:queued two']), `each queued prompt comes before its own answer (${JSON.stringify(order)})`);

  // A request for permission is a record in the conversation and follows the user's answer in the pinned bar.
  await say('ask');
  await page.waitForSelector('[data-permission=pending]');
  // The way to the request shows once the pinned request has arrived too (its own event, a moment after the record).
  await waited('the way to the pinned request', page.locator('[data-permission] button').first().waitFor({ timeout: 10000 }));
  check((await page.locator('[data-permission] button').count()) === 1, 'the record has only a way to the request, no Allow or Deny');
  // t-11727 (docs/ux/agent-chat.md F14): the request is pinned above the composer of the chat on screen, so the card that floats over the
  // window does not open for it as well (before, it opened a moment after the pinned request and had to be put aside with Later).
  await page.waitForTimeout(3000);
  check((await page.locator('.attention-card').count()) === 0, 'the floating Needs you card stays closed for the request pinned in the chat on screen');
  // AGORA_SCREENSHOTS=<dir>: the page with the pinned request and no card over it, in both themes (1440 x 900).
  if (process.env.AGORA_SCREENSHOTS) {
    const { mkdirSync } = await import('node:fs');
    const { join } = await import('node:path');
    mkdirSync(process.env.AGORA_SCREENSHOTS, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `chat-pinned-no-card-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  }
  await page.click('[data-pinned-approvals] >> text=Allow');
  const approved = await page.waitForSelector('[data-permission=approved]', { timeout: 8000 }).then(() => true, () => false);
  check(approved || (await page.locator('[data-permission=approved]').count()) === 1, 'the record reads approved once the user allowed it');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  console.log('FAIL', e.stack ?? e.message);
  failed = true;
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
