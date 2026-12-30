// t-13301. Run with the same PW_DIR and E2E_ENGINE as e2e-phone-frame.mjs.
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { serveBuild } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const server = await serveBuild({
  demoRoutes: true,
  extendDemo: 'window.demoMachines = demoMachines;',
});
const base = `http://127.0.0.1:${server.port}/`;

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
try {
  for (const lang of ['en', 'tr']) for (const scheme of ['dark', 'light']) {
    const tag = `${lang}-${scheme}`;
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, colorScheme: scheme, reducedMotion: 'reduce' });
    const page = await ctx.newPage();
    page.on('pageerror', (error) => check(false, `${tag} ${error.message}`));
    await page.addInitScript((lang) => localStorage.setItem('ui.language', lang), lang);
    await page.goto(base + '?demo-agent-namespaces#/demo');
    await page.waitForSelector('.phone__bottom');
    await page.addStyleTag({ content: 'html { transition: none !important; }' });
    await page.evaluate(async () => {
      const { demoMachines } = window;
      demoMachines.find(m => m.id === 'laptop').name = 'W'.repeat(60);
    });
    const open = async (hash, selector) => {
      await page.evaluate(hash => { location.hash = hash; }, hash);
      await page.locator(selector).first().waitFor();
      await page.evaluate(async () => { await document.fonts.ready; });
    };
    const shot = async name => {
      if (shots) await page.screenshot({ path: join(shots, `fit-${tag}-${name}.png`) });
    };
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1);
    await open('#/machines/removed-machine/permissions', '[data-missing-machine]');
    const back = page.locator('[data-missing-machine] a[href="#/machines"]');
    check(await back.isVisible() && await fits(), `${tag} a missing machine explains the way back`);
    await shot('missing-machine');
    await back.click();
    await page.waitForURL(url => url.hash === '#/machines');
    await page.locator('[data-missing-machine]').waitFor({ state: 'detached' });
    check(await page.locator('.machine-card').count() > 0, `${tag} return to the machine list clears the message`);
    await open('#/machines/laptop/updates', '[data-agent-namespaces] .kit-callout__title');
    check(await fits(), `${tag} machine name fits in the confinement notice`);
    await shot('notice');
    await open('#/machines/laptop/permissions', '[data-machine-part="permissions"][aria-current="page"]');
    check(await page.getByText('W'.repeat(60)).count() > 0, `${tag} long name loaded`);
    for (const scale of [100, 200]) {
      await page.evaluate(scale => document.documentElement.style.setProperty('font-size', scale + '%', 'important'), scale);
      check(await fits(), `${tag} ${scale}% the flow commands fit`);
      await shot('permissions-' + scale);
    }
    for (const width of [320, 390]) for (const scale of [100, 200]) {
      await page.setViewportSize({ width, height: 844 });
      await page.evaluate(scale => document.documentElement.style.setProperty('font-size', scale + '%', 'important'), scale);
      await open('#/machines', '[data-phone-machine-row="build"]');
      const diskRow = page.locator('[data-phone-machine-row="build"]');
      const diskCounter = diskRow.locator('.machine-health-meter').filter({ hasText: /^Disk/ });
      const diskReason = diskRow.locator('[data-kind="disk-critical"]');
      await diskCounter.waitFor();
      await diskReason.waitFor();
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const summary = await page.locator('.hub-strip__stats').evaluate(el => {
        const cells = [...el.querySelectorAll('.hub-stat')].map(cell => {
          const box = cell.getBoundingClientRect();
          const words = [...cell.querySelectorAll('.hub-stat__label, .hub-stat__value')];
          return { x: box.x, y: box.y, width: box.width, height: box.height,
            wordsFit: words.length === 2 && words.every(word => {
              const r = word.getBoundingClientRect();
              return r.width > 0 && r.left >= box.left - 1 && r.right <= box.right + 1
                && r.top >= box.top - 1 && r.bottom <= box.bottom + 1 && word.scrollWidth <= word.clientWidth + 1;
            }) };
        });
        const overlap = cells.some((a, i) => cells.slice(i + 1).some(b =>
          Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x) > 1
          && Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y) > 1));
        return { cells, overlap };
      });
      check(summary.cells.length === 4 && !summary.overlap && summary.cells.every(cell => cell.wordsFit) && await fits(),
        `${tag} ${width}px ${scale}% four summary counts and labels fit without overlap: ${JSON.stringify(summary)}`);
      await diskRow.scrollIntoViewIfNeeded();
      const counterWords = await diskCounter.innerText();
      const reasonWords = await diskReason.innerText();
      check(await diskCounter.isVisible() && /97/.test(counterWords), `${tag} ${width}px ${scale}% compact row shows its disk counter: ${counterWords}`);
      check(await diskReason.isVisible() && reasonWords.includes(lang === 'tr' ? 'neredeyse dolu' : 'almost full'),
        `${tag} ${width}px ${scale}% compact row explains its critical disk: ${reasonWords}`);
      const rowFits = await diskRow.evaluate(el => {
        const box = el.getBoundingClientRect();
        const words = [...el.querySelectorAll('.machine-health-meter__words')];
        return box.left >= -1 && box.right <= innerWidth + 1 && words.length === 3 && words.every(word => {
          const r = word.getBoundingClientRect();
          return r.width > 0 && r.left >= box.left - 1 && r.right <= box.right + 1 && word.scrollWidth <= word.clientWidth + 1;
        });
      });
      check(rowFits && await fits(), `${tag} ${width}px ${scale}% compact disk row and its counters fit`);
      await shot(`disk-list-${width}-${scale}`);
    }
    await open('#/machines/build', 'article[data-part="overview"] [data-disk-level="critical"]');
    const criticalDisk = page.locator('article[data-part="overview"] [data-disk-level="critical"]').first();
    await criticalDisk.scrollIntoViewIfNeeded();
    check(await criticalDisk.isVisible() && await fits(), `${tag} 200% Overview disk warning fits`);
    await shot('disk');
    await page.setViewportSize({ width: 844, height: 390 });
    await open('#/projects/demo-login/tasks', '[data-phone-board] [data-task-select]');
    for (const scale of [100, 200]) {
      await page.evaluate(scale => document.documentElement.style.setProperty('font-size', scale + '%', 'important'), scale);
      const task = page.locator('[data-lane-scroll] [data-task-select]').first();
      // Allow the column layout to respond to the new text size before measuring.
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const { height, independent } = await task.evaluate(e => {
        e.scrollIntoView({ block: 'center', inline: 'nearest' });
        const lane = e.closest('[data-lane-scroll]');
        const height = lane.clientHeight;
        const filler = document.createElement('div');
        filler.style.height = '2000px';
        lane.append(filler);
        const independent = height === lane.clientHeight && lane.scrollHeight > height;
        filler.remove();
        return { height, independent };
      });
      check(independent, `${tag} ${scale}% a long list scrolls within its column`);
      check(height >= 88 && await fits(), `${tag} ${scale}% sideways task lane has room for two touch targets (${height}px)`);
      await task.click({ trial: true, timeout: 1800 }).catch(() => check(false, `${tag} ${scale}% task can be tapped`));
      await shot('tasks-' + scale);
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(base + '#/machines/map');
    await page.waitForSelector('.fleet-map__tag');
    await page.addStyleTag({ content: 'html { transition: none !important; }' });
    await page.locator('.inspector__tabs').waitFor();
    for (const scale of [100, 200]) {
      await page.evaluate(scale => document.documentElement.style.setProperty('font-size', scale + '%', 'important'), scale);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      // Wait for the map to place labels after the pane and the text finish resizing.
      await page.waitForFunction(() => {
        const labels = document.querySelectorAll('.fleet-map__tag');
        return labels.length && [...labels].every(e => e.scrollHeight <= e.clientHeight + 1);
      }, null, { timeout: 2500 }).catch(() => {});
      const size = await page.evaluate(() => {
        const panel = document.querySelector('.inspector__panel');
        const rect = panel.getBoundingClientRect();
        const controls = panel.querySelectorAll(':scope > div:first-child button, .inspector__tabs button');
        const inside = [...controls].every(e => {
          const r = e.getBoundingClientRect();
          return r.width > 0 && r.left >= rect.left - 1 && r.right <= Math.min(innerWidth, rect.right) + 1;
        });
        const tags = [...document.querySelectorAll('.fleet-map__tag')];
        const clipped = tags.filter(tag => {
          const box = tag.getBoundingClientRect();
          return [...tag.children].some(child => {
            const r = child.getBoundingClientRect();
            return r.top < box.top - 1 || r.bottom > box.bottom + 1;
          });
        });
        return { inside, controls: controls.length, tags: tags.length, clipped: clipped.length };
      });
      check(size.inside && size.controls >= 7, `${tag} ${scale}% the close button and all details tabs fit`);
      check(size.tags > 0 && !size.clipped, `${tag} ${scale}% map labels fit (${size.clipped}/${size.tags} cut)`);
      await shot('map-' + scale);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
process.exitCode = failed ? 1 : 0;
