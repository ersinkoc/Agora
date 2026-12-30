// t-12064: the demo's machines are the same list on the desktop's Machines place and on the phone's Machines page. `?demo-update&demo-lan` adds a Mac
// (Studio Mac) to the demo's own machines; it was drawn on the phone only, because the place read the plain demo list.
// The demo pages are development pages (the dev server). With apps/web's dependencies installed and a Chromium:
//   PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chrome> node scripts/e2e-demo-machines.mjs
import { launch } from './e2e-engine.mjs';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { serveBuild } from './vite-server.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const server = await serveBuild({ demoRoutes: true });
const base = `http://127.0.0.1:${server.port}/`;
const browser = await launch(pw, { executablePath, args: ['--no-sandbox'] });
const failures = [];
try {
  for (const [label, viewport, touch] of [['desktop', { width: 1280, height: 860 }, false], ['phone', { width: 390, height: 844 }, true]]) {
    for (const flags of ['?demo-update&demo-lan']) {
      const ctx = await browser.newContext({ viewport, hasTouch: touch, isMobile: touch });
      const page = await ctx.newPage();
      await page.goto(`${base}${flags}#/machines`);
      await page.waitForTimeout(800);
      await page.keyboard.press('Escape');
      if (touch) {
        // Compact All keeps offline machines in its initially closed group.
        // Open the real group before asserting that the added demo machine is there.
        const compact = page.locator('[data-phone-machine-list]');
        await compact.waitFor();
        const offline = compact.locator('[data-health-group=offline]');
        await offline.waitFor();
        const toggle = offline.locator('.ide-group__head > button');
        await toggle.waitFor();
        assert.equal(await toggle.getAttribute('aria-expanded'), 'false', 'a fresh phone visit starts with offline machines folded');
        await toggle.tap();
        await offline.locator('[data-phone-machine-row=studio]').waitFor();
      }
      const seen = await page.getByText('Studio Mac').first().waitFor({ state: 'attached', timeout: 8000 }).then(() => true, () => false);
      if (!seen) failures.push(`${label} ${flags}: Studio Mac is not listed`);
      // What every other demo shows is still there.
      if (!await page.getByText('Laptop').first().waitFor({ state: 'attached', timeout: 3000 }).then(() => true, () => false)) failures.push(`${label} ${flags}: the demo's own machine is gone`);
      await ctx.close();
    }
  }
  // Keep the plain update demo too. All now puts Update all in the header, so its optional notice area may be empty.
  // A real kept-release notice exercises showing/hiding that area independently of the tabs and Add steps.
  for (const withNotice of [false, true]) for (const [width, height] of [[1440, 900], [1024, 700], [1024, 420], [390, 844]]) {
    const phone = width === 390;
    const page = await browser.newPage({ viewport: { width, height }, hasTouch: phone, isMobile: phone });
    page.setDefaultTimeout(10000);
    await page.goto(`${base}?demo-update&demo-lan${withNotice ? '&demo-release=ready' : ''}#/machines/map`);
    if (phone) {
      // t-12473: on a phone the map's address opens the flat map in the Office's place; it has no All machines tabs.
      await page.locator('.phone-office .fleet-map-frame').waitFor();
      assert.equal(await page.locator('.shell-machines-mapped').count(), 0);
      await page.close();
      continue;
    }
    await page.getByText('Studio Mac').first().waitFor({ state: 'attached' });
    await page.keyboard.press('Escape');
    const add = page.locator('main .shell-main-head button[aria-expanded]');
    for (const open of [false, true]) {
      for (const lines of [true, false]) {
        const sizes = [];
        for (const tab of ['health', 'plans', 'map']) {
          await page.locator(`main .kit-tabs [data-tab="${tab}"]`).click();
          await page.locator(`[data-machines-tab="${tab}"]`).waitFor();
          if ((await add.getAttribute('aria-expanded') === 'true') !== open) await add.click();
          const notices = page.locator('main .machines--lines');
          await notices.evaluate(el => { el.style.display = ''; });
          const naturalLines = await notices.evaluate(el => !!el.offsetHeight);
          if (withNotice) {
            assert.ok(naturalLines, 'the real kept-release notice must occupy its own row');
            await notices.locator('[data-release=ready]').waitFor();
          }
          await notices.evaluate((el, show) => { el.style.display = show ? '' : 'none'; }, lines);
          await page.evaluate(() => document.fonts.ready);
          if (tab === 'map') {
            await page.locator('main [data-machines-tab] [data-office-views] [role=radio]').last().click();
            await page.locator('main .fleet-map').waitFor();
          }
          const size = await page.locator('main .kit-tabs').evaluate((tabs) => {
            const main = tabs.closest('main');
            const area = tabs.closest('main > .shell-scroll, .shell-machines-mapped');
            area.scrollTop = 0;
            const title = main.querySelector('.shell-main__title').getBoundingClientRect();
            const strip = tabs.getBoundingClientRect();
            // A scrollbar can take the strip's empty end. The presses themselves must stay in place.
            const position = [title.left, title.top, strip.left, strip.top];
            for (const id of ['health', 'plans', 'map']) {
              const button = tabs.querySelector(`[data-tab="${id}"]`).getBoundingClientRect();
              position.push(button.left, button.right, button.top);
            }
            const inset = main.querySelector('[data-machines-tab]').firstElementChild.getBoundingClientRect().top - strip.bottom;
            if (area.matches('.shell-machines-mapped')) area.scrollTop = area.scrollHeight;
            const frame = main.querySelector('.fleet-map-frame');
            return { position, inset, height: tabs.offsetHeight, open: !!main.querySelector('.shell-machines-add').offsetHeight,
              lines: !!main.querySelector('.machines--lines').offsetHeight, scroll: area.scrollTop,
              gap: frame && Math.round(main.getBoundingClientRect().bottom - frame.getBoundingClientRect().bottom),
              min: parseFloat(getComputedStyle(document.documentElement).fontSize) * 17, map: frame?.querySelector('.fleet-map').offsetHeight };
          });
          sizes.push({ ...size, naturalLines });
          const capture = async (name) => {
            if (!process.env.AGORA_SCREENSHOTS || !lines) return;
            await page.locator('main').evaluate((main) => { main.firstElementChild.scrollTop = 0; });
            for (const colorScheme of ['light', 'dark']) {
              await page.emulateMedia({ colorScheme });
              await page.waitForFunction((theme) => document.documentElement.dataset.theme === theme, colorScheme);
              await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `${name}-${withNotice ? 'release' : 'plain'}-${width}-${height}-${open}-${colorScheme}.png`), animations: 'disabled' });
            }
          };
          if (tab !== 'plans') await capture(tab);
          if (tab === 'map' && height >= 700) {
            await page.locator('main [data-machines-tab] [data-office-views] [role=radio]').first().click();
            await page.locator('main .office-stage').waitFor();
            const office = await page.locator('main .office-shell').evaluate((el) => {
              const area = el.closest('.shell-machines-mapped');
              area.scrollTop = area.scrollHeight;
              return { gap: area.getBoundingClientRect().bottom - el.getBoundingClientRect().bottom,
                height: el.querySelector('.office-stage').offsetHeight };
            });
            if (Math.abs(office.gap) > 1 || office.height < size.min) failures.push(`3D ${width} add=${open} lines=${lines}: ${JSON.stringify(office)}`);
            await capture('3d');
            await page.locator('main [data-machines-tab] [data-office-views] [role=radio]').last().click();
          }
        }
        const label = `${width}x${height} notice=${withNotice} add=${open} lines=${lines}`;
        const map = sizes[2];
        if (!sizes.every((s) => s.height === map.height && s.position.every((v, i) => Math.abs(v - map.position[i]) <= 1) && s.open === open && s.lines === (lines && s.naturalLines))
          || Math.abs(map.inset - sizes[0].inset) > 1 || Math.abs(map.gap) > 1 || !(map.map >= map.min) || (height === 420 && open && !map.scroll)) {
          failures.push(`${label}: ${JSON.stringify(sizes)}`);
        }
        console.log(label, sizes.map((s) => s.height), sizes.map((s) => s.inset), map.map, map.gap, map.scroll);
      }
    }
    await page.close();
  }
  assert.deepEqual(failures, []);
  console.log('ok demo machines: the desktop place and the phone page list the same machines');
} finally {
  await browser.close();
  await server.close();
}
