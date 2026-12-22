// t-13301. Run with the same PW_DIR and E2E_ENGINE as e2e-phone-frame.mjs.
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;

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
      const { demoMachines } = await import('/src/fixtures.ts');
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
    await open('#/machines', '[data-disk-level="critical"]');
    check(await fits(), `${tag} 200% disk warning fits`);
    await page.locator('[data-disk-level="critical"]').first().scrollIntoViewIfNeeded();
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
