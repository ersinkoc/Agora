// t-11904 (agent-272's N2 on t-11614 slice 3) in a real browser: on a narrow phone (300 px) a working agent's top bar says what it is
// doing in words, not "b… · R…": while its activity line shows, the machine leaves the visible line (a screen reader still hears it).
// At 320 and at exactly 340 px the same holds, the activity cut only with a clean ellipsis and nothing over the buttons beside the title
// (t-12056). At 390 px both stay. Only agora-fake-agent (its ACP mode's `slow` turn runs one command until it is stopped).
import { dirname, join } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let passed = 0;
let failed = 0;
const shots = process.env.E2E_SHOTS;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };
const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);

let stack;
try {
  stack = await startStack({ viewport: { width: 300, height: 700 }, hostname: 'laptop-host', manifests: {
    'fake-rich.toml': `kind = "fake-rich"\ndisplay_name = "fake-rich"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify(['/bin/sh', '-c', `AGORA_FAKE_ACP_CONFIG=1 exec '${fake}' --acp`])} }\n`,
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
  // How much of each is drawn: a part cut to a letter or two is under 30 px wide.
  const line = () => page.evaluate(() => {
    const doing = document.querySelector('[data-phone-doing]');
    const machine = doing?.previousElementSibling;
    const shown = (el) => !!el && el.getBoundingClientRect().width > 1 && getComputedStyle(el).position !== 'absolute';
    // The room the line leaves it: from its start to the end of the line (the column the title sits in).
    const end = doing?.parentElement?.getBoundingClientRect().right ?? 0;
    return { doing: doing?.getBoundingClientRect().width ?? 0, room: end - (doing?.getBoundingClientRect().left ?? end), doingCut: !!doing && doing.scrollWidth > doing.clientWidth + 1,
      doingText: doing?.textContent ?? '', machineShown: shown(machine), machineText: machine?.textContent ?? '' };
  });
  const narrow = await line();
  // Main gave it 33 px ("R…"); the buttons around the title leave the line about 60 px at this width, and the activity takes all of it.
  check(narrow.doing >= 48 && narrow.room - narrow.doing <= 2, `at 300 px the activity has the whole rest of its line (${Math.round(narrow.doing)} of ${Math.round(narrow.room)} px: "${narrow.doingText}")`);
  check(!narrow.machineShown, `and the machine leaves the visible line ("${narrow.machineText}")`);
  check(narrow.machineText.length > 0, 'a screen reader still has the machine');
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `phone-doing-narrow-300-${theme}.png`) });
    }
    await page.emulateMedia({ colorScheme: null });
  }
  // t-12056: at 320 px the activity still takes the rest of its line and ends in a clean ellipsis, nothing overlaps the buttons beside
  // the title, and the machine is read out but not drawn; at exactly 340 px too (t-11904's rule was `< 340`, so at 340 the machine came
  // back and cut both: "lap… · Runni…").
  for (const w of [320, 340]) {
    await page.setViewportSize({ width: w, height: 700 });
    await page.waitForTimeout(600);
    const at = await line();
    const fit = await page.evaluate(() => {
      const doing = document.querySelector('[data-phone-doing]');
      const column = doing?.parentElement?.parentElement;
      const next = column?.nextElementSibling;
      const style = doing ? getComputedStyle(doing) : null;
      return { clean: !!style && style.textOverflow === 'ellipsis' && style.whiteSpace === 'nowrap' && style.overflow === 'hidden',
        gap: (next?.getBoundingClientRect().left ?? innerWidth) - (column?.getBoundingClientRect().right ?? innerWidth),
        page: document.scrollingElement.scrollWidth - document.scrollingElement.clientWidth };
    });
    check(at.doing >= 48 && at.room - at.doing <= 2, `at ${w} px the activity has the whole rest of its line (${Math.round(at.doing)} of ${Math.round(at.room)} px: "${at.doingText}")`);
    check(!at.doingCut || fit.clean, `at ${w} px the activity fits or ends in a clean ellipsis (cut ${at.doingCut})`);
    check(fit.gap >= 0 && fit.page === 0, `at ${w} px the title column overlaps no button (${Math.round(fit.gap)} px apart) and the page has no sideways scroll`);
    check(!at.machineShown && at.machineText.length > 0, `at ${w} px the machine is read out but not drawn ("${at.machineText}")`);
    if (shots) {
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
        await page.screenshot({ path: join(shots, `phone-doing-narrow-${w}-${theme}.png`) });
      }
      await page.emulateMedia({ colorScheme: null });
    }
  }
  // One pixel wider the machine is drawn again, so a later edit of the rule cannot widen or narrow it unnoticed.
  await page.setViewportSize({ width: 341, height: 700 });
  await page.waitForTimeout(600);
  const above = await line();
  check(above.machineShown, `at 341 px the machine is drawn again ("${above.machineText}", activity ${Math.round(above.doing)} px)`);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(600);
  const wide = await line();
  check(wide.machineShown, `at 390 px the machine stays in the line ("${wide.machineText}", activity ${Math.round(wide.doing)} px)`);
  await page.click('[data-stop-turn]').catch(() => {});
} catch (e) {
  console.error('FAIL', e);
  failed++;
} finally {
  await stack?.close?.();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
