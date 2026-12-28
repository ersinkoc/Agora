// t-9493. Opt-in acceptance for the real owner window, never a capability override.
// See docs/reviews/2026-12-16-specialist-acceptance.md for the manual checks and prerequisites.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';

if (process.env.AGORA_E2E_SPECIALISTS !== '1') {
  console.log('SKIP specialist picker: activation acceptance is disabled');
} else {
  assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use only the disposable local stack');
  assert(process.env.E2E_ENGINE !== 'webkit', 'Use Chromium for the coarse-pointer phone check');
  const { startStack } = await import('./browser-harness.mjs');
  const shots = process.env.AGORA_SCREENSHOTS;
  if (shots) mkdirSync(shots, { recursive: true });
  const stack = await startStack({ groupBy: 'project', hostname: 'laptop' });
  try {
    const { page, run, proj, origin, hubDir } = stack;
    page.setDefaultTimeout(12000);
    const agent = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert(agent);
    let assigned = false;
    const cdp = await page.context().newCDPSession(page);
    for (const width of [1280, 390]) {
      const phone = width === 390;
      await page.setViewportSize({ width, height: phone ? 844 : 900 });
      if (phone) await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
      for (const lang of ['en', 'tr']) {
        for (const theme of ['light', 'dark']) {
          const label = `specialist-${lang}-${theme}-${width}`;
          await page.emulateMedia({ colorScheme: theme });
          await page.goto(origin + '/#/');
          await page.evaluate(language => {
            localStorage.setItem('ui.language', language);
            localStorage.setItem('agora.shell.place', 'board');
          }, lang);
          await page.reload();
          await page.waitForFunction(([language, scheme]) =>
            document.documentElement.lang === language && document.documentElement.dataset.theme === scheme, [lang, theme]);
          if (phone) {
            assert(await page.evaluate(() => matchMedia('(pointer: coarse)').matches));
            await page.locator('[data-phone-tab="projects"]').click();
          }
          // No editor mounted by the test. A missing phone route must fail acceptance. Since S4 (ADR-0024 Amendment C) a project is a
          // page of the Projects place with its tabs (`data-project-view`, shell/BoardPlace.tsx; the phone's project page the same); Team is
          // one of them, under its own name in each language.
          const team = page.locator(`${phone ? '.phone' : 'main'} [data-project-view="team"]:visible`).first();
          assert.match((await team.innerText()).trim(), lang === 'en' ? /^Team\b/ : /^Ekip\b/, `${label}: the Team tab`);
          await team.click();
          const panel = page.locator('[data-project-team]');
          if (!assigned) {
            // The first built-in role establishes the local team writer (ADR-0155).
            const project = await panel.getAttribute('data-project-team');
            assert(project);
            run(['team', 'role', project, `laptop/${agent}`, 'developer', '--hub-dir', hubDir]);
            assigned = true;
          }
          const add = panel.getByRole('button', { name: lang === 'en' ? 'New specialist' : 'Yeni uzmanlık', exact: true });
          await add.click({ trial: true }); // Wait for the catalogue to finish loading.
          await add.focus();
          await page.keyboard.press('Enter');
          const group = panel.getByRole('group', { name: lang === 'en' ? 'Badge' : 'Rozet', exact: true });
          await group.waitFor();
          const buttons = group.getByRole('button');
          assert.equal(await buttons.count(), 12, label);
          const names = new Set();
          await panel.getByRole('combobox', { name: lang === 'en' ? 'Role' : 'Rol', exact: true }).focus();
          for (let i = 0; i < 12; i++) {
            await page.keyboard.press('Tab');
            const button = buttons.nth(i);
            const name = (await button.getAttribute('aria-label'))?.trim();
            assert(name && !/^(?:Badge|Rozet)\s*\d+$/i.test(name) && /\p{L}/u.test(name), `${label}: describe badge ${i + 1}`);
            names.add(name);
            const hit = await button.evaluate(el => {
              const style = getComputedStyle(el);
              const { width, height } = el.getBoundingClientRect();
              return { width, height, ring: el.matches(':focus-visible') &&
                (parseFloat(style.outlineWidth) > 0 || style.boxShadow !== 'none') };
            });
            assert(hit.ring, `${label}: keyboard focus on ${name}`);
            if (phone) assert(hit.width >= 44 && hit.height >= 44, `${label}: ${name} ${hit.width}×${hit.height}`);
            await page.keyboard.press(i % 2 ? 'Enter' : 'Space');
            assert.equal(await button.getAttribute('aria-pressed'), 'true', name);
            assert.equal(await group.locator('[aria-pressed="true"]').count(), 1, label);
          }
          assert.equal(names.size, 12, label);
          assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), label);
          if (shots) await group.screenshot({ path: join(shots, label + '.png'), animations: 'disabled' });
          console.log('ok', label);
        }
      }
    }
    assert.deepEqual(stack.errors, []);
  } finally { await stack.close(); }
}
