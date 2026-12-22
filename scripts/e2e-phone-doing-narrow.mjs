// t-12619 (the maintainer chose option C): keep the machine and move the activity to its own line only when needed.
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let passed = 0;
let failed = 0;
const shots = process.env.E2E_SHOTS;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };
const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);

// Keep the fake agent's slow turn open. On the test's signals add a long edit and then a short command to that same turn.
const tools = `
  const { existsSync } = require('node:fs');
  const child = require('node:child_process').spawn(process.argv[1], ['--acp'], {
    env: { ...process.env, AGORA_FAKE_ACP_CONFIG: '1' }, stdio: ['inherit', 'pipe', 'inherit']
  });
  const path = 'packages/long-directory/components/ActivityView.tsx';
  require('node:readline').createInterface({ input: child.stdout }).on('line', line => {
    console.log(line);
    const msg = JSON.parse(line);
    if (msg.params?.update?.toolCallId !== 't4') return;
    const steps = [
      ['edit', { toolCallId: 't5', kind: 'edit', title: 'edit', locations: [{ path }], rawInput: { path } }],
      ['command', { toolCallId: 't6', kind: 'execute', title: 'sleep' }],
      ['gap', null],
    ];
    const timer = setInterval(() => {
      if (!existsSync(steps[0][0])) return;
      const [, tool] = steps.shift();
      if (tool) {
        msg.params.update = { sessionUpdate: 'tool_call', status: 'in_progress', ...tool };
        console.log(JSON.stringify(msg));
      } else {
        for (const toolCallId of ['t4', 't5', 't6']) {
          msg.params.update = { sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' };
          console.log(JSON.stringify(msg));
        }
        clearInterval(timer);
      }
    }, 100);
    child.once('exit', () => clearInterval(timer));
  });
`;

let stack;
try {
  stack = await startStack({ viewport: { width: 300, height: 700 }, hostname: 'laptop-host', manifests: {
    'fake-rich.toml': `kind = "fake-rich"\ndisplay_name = "fake-rich"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([process.execPath, '-e', tools, fake])} }\n`,
  } });
  const { page, run, proj } = stack;
  page.setDefaultTimeout(20000);
  const id = run(['agent', 'start', 'fake-rich', '--cwd', proj]).match(/agent-\d+/)?.[0];
  await page.evaluate((a) => { window.location.hash = `#/agent/${encodeURIComponent(`laptop/${a}`)}`; }, id);
  await page.waitForSelector('form textarea', { timeout: 30000 });
  for (let i = 0; i < 5; i++) {
    await page.fill('form textarea', 'slow');
    await page.waitForTimeout(300);
    if ((await page.inputValue('form textarea')) === 'slow') break;
  }
  await page.click('[data-send]');
  await page.waitForSelector('[data-phone-doing]', { timeout: 30000 });
  await page.waitForTimeout(500);
  // t-11904, t-12056: cover both sides of the old 340px boundary too. Use the actual space beside the buttons.
  const top = page.locator('.phone__top');
  for (const lang of ['en', 'tr']) for (const theme of ['dark', 'light', 'starter-classic']) {
    await page.evaluate(([lang, theme]) => {
      localStorage.setItem('ui.language', lang);
      localStorage.setItem('agora.theme', theme === 'light' ? 'light' : 'dark');
      localStorage.setItem('agora.theme.choice.v1', JSON.stringify({ dark: theme === 'starter-classic' ? theme : 'dark', light: 'light' }));
      localStorage.setItem('agora.theme.choice.at.v1', String(Date.now()));
    }, [lang, theme]);
    await page.reload();
    await top.locator('[data-phone-doing]').waitFor();
    await page.evaluate(() => document.fonts.ready);
    for (const width of [300, 320, 340, 341, 360, 375, 390, 600]) {
      await page.setViewportSize({ width, height: 844 });
      await page.waitForFunction(w => innerWidth === w, width);
      const line = await top.evaluate(async (bar) => {
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const activity = bar.querySelector('[data-phone-doing]');
        const machine = bar.querySelector('[data-phone-machine]') ?? activity.previousElementSibling;
        const column = bar.querySelector('h1').parentElement.getBoundingClientRect();
        const a = activity.getBoundingClientRect(), m = machine.getBoundingClientRect();
        const controls = [...bar.querySelectorAll('button')].map(b => b.getBoundingClientRect()).filter(b => b.width);
        const inside = r => r.left >= 0 && r.right <= innerWidth + 1 && r.top >= bar.getBoundingClientRect().top && r.bottom <= bar.getBoundingClientRect().bottom + 1;
        const style = getComputedStyle(activity);
        return {
          shown: m.width > 1 && getComputedStyle(machine).position !== 'absolute' && !!machine.textContent,
          whole: activity.scrollWidth <= activity.clientWidth + 1, text: activity.textContent,
          clean: style.textOverflow === 'ellipsis' && style.whiteSpace === 'nowrap' && style.overflow === 'hidden',
          second: a.top >= m.bottom - 1, space: Math.round(column.width), width: Math.round(a.width),
          fits: inside(a) && inside(m) && controls.length >= 3 && controls.every(r => inside(r) && (r.right <= column.left || r.left >= column.right))
            && document.scrollingElement.scrollWidth <= document.scrollingElement.clientWidth,
          lang: document.documentElement.lang, theme: document.documentElement.dataset.theme, flat: document.documentElement.dataset.layout === 'flat',
        };
      });
      const label = `${lang} ${theme} ${width}`;
      check(line.lang.startsWith(lang) && line.theme === (theme === 'light' ? 'light' : 'dark') && (theme !== 'starter-classic' || line.flat), `${label}: language and theme`);
      check(line.fits && line.shown && line.text && (line.whole || (width === 300 && line.clean)) && (width !== 600 || !line.second),
        `${label}: machine and activity fit beside the controls ${JSON.stringify(line)}`);
      if (shots) await top.screenshot({ path: join(shots, `phone-doing-${width}-${lang}-${theme}.png`), animations: 'disabled' });
    }
  }
  await page.setViewportSize({ width: 480, height: 844 });
  const height = () => top.evaluate(el => el.offsetHeight);
  const label = top.locator('[data-phone-doing]');
  const command = await label.textContent();
  writeFileSync(join(proj, 'edit'), '');
  await label.filter({ hasText: 'ActivityView.tsx' }).waitFor();
  const editing = await height();
  writeFileSync(join(proj, 'command'), '');
  await label.filter({ hasText: command }).waitFor();
  const after = await height();
  check(editing === after, `480px: long edit ${editing}, next command ${after}`);
  // A turn without a tool line has the same height as one running a command. An idle agent gives the space back.
  await page.setViewportSize({ width: 320, height: 844 });
  const running = await height();
  writeFileSync(join(proj, 'gap'), '');
  await label.waitFor({ state: 'detached' });
  await top.locator('.phone-activity').waitFor({ state: 'attached' });
  const waiting = await height();
  await page.click('[data-stop-turn]');
  await page.locator('[data-stop-turn]').waitFor({ state: 'hidden' });
  await top.locator('.phone-activity').waitFor({ state: 'detached' });
  const idle = await height();
  check(waiting === running && idle < waiting, `320px: command ${running}, gap ${waiting}, idle ${idle}`);
} catch (e) {
  console.error('FAIL', e);
  failed++;
} finally {
  await stack?.close?.();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
