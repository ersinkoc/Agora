// ADR-0161 in a real browser: a chat agent's one-line activity goes from the fake ACP agent (agora-fake-agent --acp) through the
// bridge, the node and the hub to the window. While its `slow` turn runs a command (a tool call in progress, no path), the agent's card
// in the Agents list says "Running a command" in its tooltip (its second line is the model since t-5849, 8320e5029; a request's words
// stay on it); once the turn ends the words are gone. A window opened while the call runs gets them from its snapshot. Home's card for the agent says it too (t-4699), the frame's short card or the old frame's tile.
// Screenshots of the list in both themes go to E2E_SHOTS (when set).
// Only agora-fake-agent is used. See browser-harness.mjs for prerequisites.
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
// The fake agent sits beside the agora under test, as browser-harness.mjs takes it: AGORA_TEST_BINARY, else AGORA_PERF_BIN, else this
// tree's debug build (t-12169's sweep: with another build named, this tree's target/debug has no fake agent and the agent never started).
const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const argv = [fake, '--acp'];
const manifest = `kind = "fake-acp"\ndisplay_name = "fake-acp"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify(argv)} }\n`;
const WORDS = 'Running a command';

let stack;
try {
  stack = await startStack();
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests/fake-acp.toml'), manifest);
  const agent = run(['agent', 'start', 'fake-acp', '--cwd', proj]).match(/agent-\d+/)?.[0];
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  await page.waitForSelector('form textarea', { timeout: 30000 });
  // The Agents list is on the home page: one window watches it there (the line comes as a frame), the other sends the prompt.
  const sel = `[data-agent-row$="/${agent}"]`;
  const watch = await page.context().newPage();
  await watch.goto(`${origin}/#/`);
  await watch.locator(sel).first().waitFor({ timeout: 30000 });
  check(!((await watch.locator(sel).first().getAttribute('title')) ?? '').includes(WORDS), 'an idle agent says no activity');
  // Home's card for the agent (the only agent of this stack): its one line, `tile__line` (the frame) or `tile__activity` (the old frame).
  // The frame opens the place it was last on (here Agents), so a Home window opens on Home and then puts that choice back for the others.
  const onCard = (p, want, ms = 15000) => p.waitForFunction(([words, w]) => [...document.querySelectorAll('.tile .tile__line, .tile .tile__activity')]
    .some((e) => (e.textContent ?? '').includes(words)) === w, [WORDS, want], { timeout: ms }).then(() => true, () => false);
  const homeWindow = async (scheme) => {
    const p = await page.context().newPage();
    await p.addInitScript((s) => {
      if (s) localStorage.setItem('agora.theme', s);
      if (sessionStorage.getItem('e2e.home') === null) { sessionStorage.setItem('e2e.home', localStorage.getItem('agora.shell.place') ?? ''); localStorage.setItem('agora.shell.place', 'home'); }
    }, scheme);
    await p.goto(`${origin}/#/`);
    await p.locator('.tile').first().waitFor({ timeout: 30000 });
    await p.evaluate(() => { const was = sessionStorage.getItem('e2e.home'); if (was) localStorage.setItem('agora.shell.place', was); else localStorage.removeItem('agora.shell.place'); });
    return p;
  };
  const homeWin = await homeWindow();
  check(await onCard(homeWin, false, 2000), 'an idle agent\'s Home card says no activity');

  const say = async text => {
    for (let i = 0; i < 5; i++) {
      await page.fill('form textarea', text);
      await page.waitForTimeout(400);
      if ((await page.inputValue('form textarea')) === text) break;
    }
    await page.click('button:has-text("Send")');
  };
  await say('slow');
  // The list card's tooltip, which has every fact in words (Explorer's agentRow).
  const said = (p, want, ms = 15000) => p.waitForFunction(([s, words, w]) => (document.querySelector(s)?.getAttribute('title') ?? '').includes(words) === w,
    [sel, WORDS, want], { timeout: ms }).then(() => true, () => false);
  check(await said(watch, true), `while the command runs, the list card's tooltip says "${WORDS}" (a frame)`);
  check(await onCard(homeWin, true), `while the command runs, its Home card says "${WORDS}" too (t-4699)`);

  // A window that opens while the call runs: the line comes with the snapshot.
  for (const scheme of ['dark', 'light']) {
    const other = await page.context().newPage();
    await other.addInitScript((s) => { localStorage.setItem('agora.theme', s); }, scheme);
    await other.goto(`${origin}/#/`);
    check(await said(other, true), `a window opened meanwhile (${scheme}) says it from its snapshot`);
    if (process.env.E2E_SHOTS) await other.screenshot({ path: join(process.env.E2E_SHOTS, `activity-${scheme}.png`) });
    await other.close();
    const card = await homeWindow(scheme);
    check(await onCard(card, true), `a Home window opened meanwhile (${scheme}) says it on the agent's card`);
    if (process.env.E2E_SHOTS) await card.screenshot({ path: join(process.env.E2E_SHOTS, `activity-home-${scheme}.png`) });
    await card.close();
  }

  await page.click('button[title^="Ends this turn"]');
  check(await said(watch, false), 'once the turn ends, the line is gone');
  check(await onCard(homeWin, false), 'and gone from its Home card');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  console.log('FAIL', e.stack ?? e.message);
  if (process.env.E2E_SHOTS) await stack?.page.screenshot({ path: join(process.env.E2E_SHOTS, 'activity-fail.png') }).catch(() => {});
  failed = true;
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
