// With apps/web's dependencies installed: PW_DIR=<dir containing node_modules/playwright-core> node scripts/e2e-card-editor.mjs
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';
import { chooseFrame } from './e2e-frame.mjs';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null } });
await server.listen();
const url = `http://127.0.0.1:${server.httpServer.address().port}/#/demo`;
const shots = process.env.AGORA_SCREENSHOTS;
const browser = await launch(pw, { executablePath, args: ['--no-sandbox'] });
const open = page => page.locator('[data-card-themes]').click();
const apply = async page => {
  await page.locator('.card-editor [data-variant=primary]').click();
  await page.locator('.card-editor').waitFor({ state: 'hidden' });
};
const saved = page => page.evaluate(() => JSON.parse(localStorage.getItem('fleet.cardThemes.v1')).custom);
try {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en' });
  await chooseFrame(ctx, 'shell');
  const a = await ctx.newPage(), b = await ctx.newPage();
  for (const [page, name] of [[a, 'First'], [b, 'Second']]) {
    await page.goto(url);
    await open(page);
    await page.locator('[data-preset=minimal]').click();
    await page.locator('.card-editor input').fill(name);
  }
  await apply(a);
  await apply(b);
  assert.deepEqual((await saved(a)).map(c => c.name).sort(), ['First', 'Second']);
  await a.locator('[data-agent-row][data-frame=plain]').first().waitFor();
  await open(a);
  await a.getByRole('button', { name: 'Remove design' }).click();
  await a.keyboard.press('Escape');
  await a.reload();
  await open(a);
  assert.equal(await a.locator('[data-preset^=user-]').count(), 2);
  await a.getByRole('button', { name: 'Save a copy' }).click();
  await a.locator('.card-editor').waitFor({ state: 'hidden' });
  assert.equal((await saved(a)).length, 3);
  await open(a);
  await a.locator('[data-preset=dossier]').click();
  await a.locator('[data-preview-source]').selectOption({ index: 1 });
  await a.locator('[data-card-option=spacing]').selectOption('roomy');
  await a.locator('[data-card-option=featured]').selectOption('model');
  await a.locator('.card-editor input').fill('Portable');
  await a.locator('[data-card-files]').click();
  const [file] = await Promise.all([a.waitForEvent('download'), a.locator('[data-export-card]').click()]);
  const raw = readFileSync(await file.path(), 'utf8');
  assert.equal(JSON.parse(raw).designs[0].name, 'Portable');
  assert(!raw.includes('opus'));
  await a.keyboard.press('Escape');
  await open(a);
  await a.locator('[data-card-files]').click();
  const [backup] = await Promise.all([a.waitForEvent('download'), a.locator('[data-export-library]').click()]);
  assert.equal(JSON.parse(readFileSync(await backup.path(), 'utf8')).designs.length, 3);
  const importFile = async () => {
    await a.locator('[data-card-files]').click();
    await a.locator('input[type=file]').last().setInputFiles(await file.path());
    await a.locator('[data-import-card]').waitFor({ state: 'hidden' });
    assert.equal(await a.locator('.card-editor input').inputValue(), 'Portable');
    assert.equal(await a.locator('[data-card-option=spacing]').inputValue(), 'roomy');
    assert.equal(await a.locator('[data-card-option=featured]').inputValue(), 'model');
  };
  await importFile();
  await a.keyboard.press('Escape');
  assert.equal((await saved(a)).length, 3);
  await open(a);
  await importFile();
  await apply(a);
  await a.reload();
  await a.locator('[data-agent-row] [data-featured][data-fact=model]').first().waitFor();
  assert.equal((await saved(a)).length, 4);
  console.log('ok  export, backup, import cancellation, save and reload');
  await open(a);
  await a.evaluate(() => { Storage.prototype.setItem = () => { throw new DOMException('Full', 'QuotaExceededError'); }; });
  await a.locator('.card-editor [data-variant=primary]').click();
  await a.locator('.card-editor [role=alert]').waitFor();
  await ctx.close();
  console.log('ok  two tabs, cancelled deletion, reload, copy and failed write');

  for (const scheme of ['light', 'dark']) {
    const phone = await browser.newPage({ viewport: { width: 390, height: 820 }, hasTouch: true, isMobile: true, colorScheme: scheme, locale: 'tr' });
    await phone.goto(url.replace('#/demo', '#/'));
    await phone.locator('[data-phone-tab=agents]').click();
    await open(phone);
    await phone.locator('[data-preset=dossier]').click();
    const geometry = await phone.locator('.card-editor').evaluate(dialog => {
      const strip = dialog.querySelector('.card-gallery');
      strip.scrollLeft = 500;
      dialog.scrollLeft = 500;
      const inView = el => {
        const rect = el.getBoundingClientRect();
        return rect.left >= 0 && rect.right <= innerWidth && rect.top >= 0 && rect.bottom <= innerHeight;
      };
      return { galleryMoves: strip.scrollLeft > 0, fixed: !dialog.scrollLeft && dialog.scrollWidth <= dialog.clientWidth + 1,
        title: inView(dialog.querySelector('h2')), apply: inView(dialog.querySelector('[data-variant=primary]')) };
    });
    assert.deepEqual(geometry, { galleryMoves: true, fixed: true, title: true, apply: true });
    const selected = phone.locator('.card-gallery [aria-pressed=true]');
    await selected.scrollIntoViewIfNeeded();
    if (shots) {
      mkdirSync(shots, { recursive: true });
      await phone.screenshot({ path: join(shots, `cards-phone-${scheme}.png`) });
    }
    if (engine === 'chromium') {
      await phone.emulateMedia({ forcedColors: 'active' });
      assert.equal(await selected.evaluate(el => getComputedStyle(el).outlineStyle), 'double');
      if (shots) await phone.screenshot({ path: join(shots, `cards-forced-${scheme}.png`) });
    }
    await phone.close();
    console.log(`ok  ${scheme} phone gallery and selection`);
  }
} finally {
  await browser.close();
  await server.close();
}
