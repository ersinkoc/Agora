// A small standalone browser walk, not a live-app test or a performance measurement.
// PW_MODULE and SHARP_MODULE can name existing tool modules; CHROME its browser.
import { createRequire } from 'node:module';
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PW_MODULE || 'playwright-core');
const sharp = require(process.env.SHARP_MODULE || 'sharp');
const browser = await chromium.launch({ executablePath: process.env.CHROME || undefined, headless: true });
const base = new URL('./', import.meta.url);
const checks = [];
const ok = (name) => { checks.push(name); console.log(`ok ${name}`); };
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1100 }, reducedMotion: 'no-preference' });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('requestfailed', (r) => errors.push(`${r.url()}: ${r.failure()?.errorText}`));
  await page.goto(new URL('index.html', base).href);
  await page.evaluate(() => document.fonts.ready);
  assert.equal(await page.locator('.character').count(), 6);
  assert.equal(await page.locator('.fleet-agent').count(), 30);
  assert.equal(await page.locator('.scale-sample .art').count(), 18);
  const sizes = await page.locator('.scale-sample').first().locator('.art').evaluateAll((els) => els.map((e) => e.getBoundingClientRect().width));
  assert.deepEqual(sizes, [16, 24, 40]);
  ok('six characters, 30 agents and exact 16/24/40 pixel samples');

  for (const id of ['visor', 'pilot', 'scout', 'orb', 'console', 'spark']) {
    await page.locator(`[data-character="${id}"]`).click();
    assert.equal(await page.locator('#download-static').getAttribute('href'), `svg/${id}.svg`);
    const color = await page.locator('#hero .art').evaluate((e) => getComputedStyle(e).color);
    assert.notEqual(color, 'rgb(238, 240, 248)', 'identity token must resolve');
    await page.locator('[data-mode="logo"]').click();
    if (id !== 'spark') {
      await page.waitForFunction(() => [...document.querySelectorAll('.provider')].every((e) => e.complete && e.naturalWidth > 0));
      assert.equal(await page.locator('.provider').count(), 3);
    }
  }
  await page.locator('[data-character="visor"]').click();
  for (const id of ['working', 'blocked', 'done', 'idle', 'failed']) {
    await page.locator(`[data-state-choice="${id}"]`).click();
    assert.equal(await page.locator('#hero .art').getAttribute('data-state'), id);
    assert.equal(await page.locator('#context-list .state-ring').count(), 2, 'conversation author has no ring');
  }
  await page.locator('[data-mode="emoji"]').click();
  assert.equal(await page.locator('#context-list .unicode').count(), 3);
  await page.locator('[data-mode="character"]').click();
  await page.locator('[data-state-choice="working"]').click();
  await page.locator('[data-character="pilot"]').focus();
  await page.keyboard.press('Enter');
  assert.equal(await page.locator('[data-character="pilot"]').evaluate((e) => document.activeElement === e), true);
  await page.locator('[data-character="visor"]').click();
  ok('all characters, states, display modes, download links and keyboard focus');

  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: width === 1440 ? 1100 : 844 });
    for (const theme of ['dark', 'light']) {
      await page.evaluate((t) => { if (document.documentElement.dataset.theme !== t) document.getElementById('theme').click(); }, theme);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true, `${width}/${theme} has horizontal overflow`);
      const shot = await page.screenshot({ fullPage: true, animations: 'disabled' });
      writeFileSync(new URL(`preview-${width}-${theme}.webp`, base), await sharp(shot).webp({ quality: 72 }).toBuffer());
    }
  }
  ok('dark/light desktop and phone screenshots, no horizontal overflow');

  await page.locator('#motion').uncheck();
  assert.equal(await page.locator('#hero .state-ring').evaluate((e) => getComputedStyle(e).animationName), 'none');
  await page.locator('#motion').check();
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.waitForFunction(() => document.getElementById('motion').disabled);
  assert.equal(await page.locator('#motion').isDisabled(), true);
  assert.equal(await page.locator('#hero .state-ring').evaluate((e) => getComputedStyle(e).animationName), 'none');
  assert.equal(await page.locator('#hero .body').evaluate((e) => getComputedStyle(e).animationName), 'none');
  ok('manual pause and OS reduced-motion preference stop animation');

  const manifest = JSON.parse(readFileSync(new URL('manifest.json', base), 'utf8'));
  for (const c of manifest.characters) {
    for (const file of [c.svg, c.working]) {
      const source = readFileSync(new URL(file, base), 'utf8');
      assert.doesNotMatch(source, /<script|<image|(?:href|src)=|data:/i);
      assert.ok(statSync(new URL(file, base)).size < 1024, `${file} exceeds 1 KB`);
    }
  }
  await page.goto(new URL('svg/visor-working.svg', base).href);
  assert.equal(await page.locator('.body').evaluate((e) => getComputedStyle(e).animationName), 'none');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  assert.equal(await page.locator('.body').evaluate((e) => getComputedStyle(e).animationName), 'work');
  ok('12 SVGs below 1 KB with no embedded or remote content; exported animation respects reduced motion');
  assert.deepEqual(errors, []);
  ok('no browser errors or failed local asset requests');
  writeFileSync(new URL('validation.json', base), `${JSON.stringify({ checks, browser: browser.version(), screenshots: ['preview-1440-dark.webp', 'preview-1440-light.webp', 'preview-390-dark.webp', 'preview-390-light.webp'] }, null, 2)}\n`);
} finally {
  await browser.close();
}
