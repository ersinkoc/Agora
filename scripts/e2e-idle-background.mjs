// t-19505 in a real browser with a real node's figures: an agent whose turn is over while a program it started still computes reads
// "Idle · background", not plain "Idle", and plain "Idle" again once that program ended.
//   1. At rest: no word of it in the Agents list, the foot or the ring.
//   2. The program computes: the list, the pane's head, the foot and the ring's name say it; the agent stays counted as idle.
//   3. It ends: every one of them is as before.
// The agent is agora-fake-agent behind a small starter that runs a busy program while a file is there. The node says what an agent uses
// every 10 s, so this takes about a minute and a half. E2E_SHOTS=<dir> writes pictures in both languages, both themes and on a phone.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(bin ? join(bin, '..') : join(root, 'target/debug'), 'agora-fake-agent');

const stack = await startStack({ hostname: 'laptop-host' });
try {
  const { page, run, home, proj, errors, origin } = stack;
  page.setDefaultTimeout(15000);
  const flag = join(home, 'busy.flag'), starter = join(home, 'starter.mjs');
  // The busy program looks for the file itself and ends without it; it also ends after three minutes, whatever happens to this script.
  const busy = `const fs=require('fs');const end=Date.now()+180000;while(Date.now()<end&&fs.existsSync(${JSON.stringify(flag)})){const t=Date.now()+200;while(Date.now()<t);}`;
  writeFileSync(starter, `import { spawn } from 'node:child_process'; import { existsSync } from 'node:fs';
const agent = spawn(${JSON.stringify(fake)}, ['--acp'], { stdio: 'inherit', windowsHide: true });
let on = false;
setInterval(() => { const now = existsSync(${JSON.stringify(flag)}); if (now && !on) for (let i = 0; i < 2; i++) spawn(process.execPath, ['-e', ${JSON.stringify(busy)}], { stdio: 'ignore', windowsHide: true }); on = now; }, 300);
agent.on('exit', (c) => process.exit(c ?? 0)); process.on('exit', () => agent.kill());
`);
  writeFileSync(join(home, 'manifests/fake-acp.toml'), `kind = "fake-acp"\ndisplay_name = "fake-acp"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([process.execPath, starter])} }\n`);
  const id = run(['agent', 'start', 'fake-acp', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!id, `an agent started (${id})`);
  await page.goto(`${origin}/#/agents`);
  const row = page.locator('[data-agent-row]').first();
  await row.waitFor();
  await row.click();
  await page.locator('[data-pane-who-state]').first().waitFor({ state: 'attached' });
  const read = () => page.evaluate(() => ({
    row: document.querySelector('[data-agent-row] [data-agent-state-words], [data-agent-row]')?.textContent ?? '',
    head: document.querySelector('[data-pane-who-state]')?.textContent ?? '', foot: document.querySelector('.shell-status')?.textContent ?? '',
    ring: document.querySelector('.fleet-ring')?.getAttribute('aria-label') ?? '',
  }));
  const until = (on, ms) => page.waitForFunction((on) => /background/.test(document.querySelector('.fleet-ring')?.getAttribute('aria-label') ?? '') === on, on, { timeout: ms, polling: 500 }).then(() => true, () => false);
  await page.waitForFunction(() => /1 idle/.test(document.querySelector('.fleet-ring')?.getAttribute('aria-label') ?? ''), null, { timeout: 30000 });
  // Two rounds of readings of the agent at rest.
  await page.waitForTimeout(22000);
  const rest = await read();
  check(!/background/.test(Object.values(rest).join(' ')), `at rest it is plain Idle (${JSON.stringify(rest)})`);

  writeFileSync(flag, ''); let at = Date.now();
  check(await until(true, 90000), `the word comes while the program computes (after ${Math.round((Date.now() - at) / 1000)} s)`);
  const on = await read();
  check(/Idle · busy in the background/.test(on.row), `the list says it ("${on.row}")`);
  check(/Idle · background/.test(on.head), `the pane's head says it ("${on.head}")`);
  check(/1 in the background/.test(on.foot), `the foot counts it ("${on.foot}")`);
  check(on.ring === '1 idle, 1 of them busy in the background', `and it stays counted as idle ("${on.ring}")`);
  if (shots) {
    // The pictures are taken side by side, each in a window of its own. A window opened now has to hear a figure first: it waits for the word.
    const state = await page.context().storageState(), browser = page.context().browser();
    const shot = async ([name, width, height, lang, theme, scale, places, view]) => {
      const c = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height }, storageState: state, colorScheme: theme, reducedMotion: 'reduce', hasTouch: width < 700, isMobile: width < 700 });
      const p = await c.newPage();
      await p.addInitScript(([l, v]) => { localStorage.setItem('ui.language', l); if (v) localStorage.setItem('fleet.listView.v1', JSON.stringify({ v: 1, view: v })); }, [lang, view]);
      await p.goto(`${origin}/#/`);
      await p.waitForFunction(() => /arka planda|background/.test(document.body.textContent), null, { timeout: 110000, polling: 500 }).catch(() => check(false, `${name}: no word in a window opened later`));
      await p.evaluate((x) => document.documentElement.style.setProperty('--text-scale', String(x), 'important'), scale);
      for (const [what, hash] of places) { await p.evaluate((h) => { location.hash = h; }, hash); await p.waitForTimeout(900); await p.screenshot({ path: join(shots, `${name}-${what}.png`) }); }
      await c.close();
    };
    const agent = `#/agent/laptop/${id}`, wide = [['home', '#/home'], ['agents', '#/agents'], ['machine', '#/machines/laptop'], ['project', '#/projects'], ['map', '#/machines/map'], ['office', '#/office'], ['agent', agent]];
    await Promise.all([['wide-tr-light', 1440, 900, 'tr', 'light', 1, wide], ['wide-en-dark', 1440, 900, 'en', 'dark', 1, wide],
      ['phone-tr-light', 390, 844, 'tr', 'light', 1, [['home', '#/'], ['agents', '#/agents'], ['agent', agent]]], ['phone-tr-large', 360, 740, 'tr', 'dark', 1.5, [['home', '#/'], ['agents', '#/agents'], ['agent', agent]]],
      ...['line', 'tiles', 'table', 'detail'].flatMap((v) => [[`list-${v}`, 1280, 800, 'tr', 'light', 1, [['agents', '#/agents']], v], [`list-${v}-phone-large`, 360, 740, 'tr', 'light', 1.5, [['agents', '#/agents']], v]])].map(shot));
  }
  rmSync(flag, { force: true }); at = Date.now();
  check(await until(false, 100000), `the word goes when the program ended (after ${Math.round((Date.now() - at) / 1000)} s)`);
  const off = await read();
  check(!/background/.test(Object.values(off).join(' ')) && off.ring === '1 idle', `plain Idle again (${JSON.stringify(off)})`);
  check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
} catch (e) { check(false, e.stack ?? String(e)); } finally { await stack.close(); }
process.exit(failed ? 1 : 0);
