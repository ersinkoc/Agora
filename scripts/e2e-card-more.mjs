// With apps/web's dependencies installed: PW_DIR=<dir containing node_modules/playwright-core> node scripts/e2e-card-more.mjs
// The back of an agent's card (docs/ux/agent-cards.md section 3), keyboard only: More opens it, focus lands on its first action, one card is
// open at a time, Escape (or Less) closes it and gives focus back to More of the same card; the row's own menus are still there. On the
// phone the sheet also closes on a swipe down from its grab and on Back, and leaves no history entry behind (t-11990); Forward past
// the entry of a sheet whose action opened a page reaches that page (agent-272's note 2).
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { chooseFrame } from './e2e-frame.mjs';
import { checkA11y } from './browser-harness.mjs';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null } });
await server.listen();
const url = `http://127.0.0.1:${server.httpServer.address().port}/#/demo`;
const browser = await launch(pw, { executablePath, args: ['--no-sandbox'] });
const active = page => page.evaluate(() => ({ more: document.activeElement?.getAttribute('data-agent-more'), back: !!document.activeElement?.closest('[data-agent-back]'), action: document.activeElement?.hasAttribute('data-back-action') }));
try {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en' });
  await chooseFrame(ctx);
  const page = await ctx.newPage();
  await page.goto(url);
  await page.locator('[data-agent-row]').first().waitFor();
  const ids = await page.locator('[data-agent-more]').evaluateAll(els => els.map(el => el.getAttribute('data-agent-more')));
  assert(ids.length >= 2, 'the demo has two agents or more');
  const [first, second] = ids;

  // Keyboard only: the card, then More (Tab), Enter.
  await page.locator(`[data-agent-row="${first}"]`).focus();
  // Safari's own rule on a Mac: plain Tab passes buttons by, Option+Tab reaches them.
  const tab = process.env.E2E_ENGINE === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab';
  for (let i = 0; i < 6 && (await active(page)).more !== first; i++) await page.keyboard.press(tab); // past the card's own stops (its context meter)
  assert.equal((await active(page)).more, first, `${tab} from the card reaches its More`);
  assert.equal(await page.locator(`[data-agent-more="${first}"]`).getAttribute('aria-expanded'), 'false');
  assert.match(await page.locator(`[data-agent-more="${first}"]`).getAttribute('aria-label'), /^More for /, 'More names its agent');
  await page.keyboard.press('Enter');
  await page.locator(`[data-agent-back="${first}"]`).waitFor();
  assert.deepEqual(await active(page), { more: null, back: true, action: true }, 'focus lands on the first action');
  assert.match(await page.locator(`[data-agent-back="${first}"]`).getAttribute('aria-label'), /^More for /);
  assert.equal(await page.locator(`[data-agent-back="${first}"][role=group]`).count(), 1);
  assert.equal(await page.locator(`[data-agent-less="${first}"]`).getAttribute('aria-expanded'), 'true');
  assert.equal(await page.locator('[data-agent-back]').count(), 1);
  await checkA11y(page, { include: `[data-agent-back="${first}"]`, label: 'the back of an agent card', themes: ['dark', 'light'] });

  // Escape closes it and returns to More of the same card.
  await page.keyboard.press('Escape');
  await page.locator(`[data-agent-back="${first}"]`).waitFor({ state: 'detached' });
  await page.waitForFunction(id => document.activeElement?.getAttribute('data-agent-more') === id, first, { timeout: 3000 });
  assert.equal((await active(page)).more, first, 'Escape gives focus back to More');

  // One at a time.
  await page.locator(`[data-agent-more="${first}"]`).click();
  await page.locator(`[data-agent-back="${first}"]`).waitFor();
  await page.locator(`[data-agent-row="${second}"]`).hover();
  await page.locator(`[data-agent-more="${second}"]`).click();
  await page.locator(`[data-agent-back="${second}"]`).waitFor();
  assert.equal(await page.locator('[data-agent-back]').count(), 1, 'opening another card closes the first');

  // Less closes it too, and the row's menus are still there (nothing was removed).
  await page.locator(`[data-agent-less="${second}"]`).click();
  await page.locator(`[data-agent-back="${second}"]`).waitFor({ state: 'detached' });
  await page.waitForFunction(id => document.activeElement?.getAttribute('data-agent-more') === id, second, { timeout: 3000 });
  await page.locator(`[data-agent-row="${second}"]`).click({ button: 'right' });
  await page.getByRole('menu').waitFor();
  await page.keyboard.press('Escape');
  assert.ok(await page.locator(`[data-agent-actions] button[aria-label^="Actions for"]`).count() > 0, 'the row keeps its ⋯ menu');
  console.log('ok  More opens the back of a card, one at a time, by keyboard, and gives focus back');

  // An action on the back leaves focus to what it opens: Choose card design opens the design picker with focus inside it.
  await page.locator(`[data-agent-more="${first}"]`).click();
  await page.locator(`[data-agent-back="${first}"]`).waitFor();
  await page.locator(`[data-agent-back="${first}"] [data-back-action]`, { hasText: 'Choose card design' }).click();
  await page.locator('[data-row-design]').waitFor();
  assert.ok(await page.evaluate(() => !!document.activeElement?.closest('[data-row-design]')), 'focus is inside the design picker');
  assert.equal(await page.locator('[data-agent-back]').count(), 0, 'the back closed');
  await page.keyboard.press('Escape');
  await page.locator('[data-row-design]').waitFor({ state: 'hidden' });
  console.log('ok  an action on the back leaves focus to what it opens (the design picker)');

  // Reduced motion: the back shows at once.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.locator(`[data-agent-more="${first}"]`).click();
  const back = page.locator(`[data-agent-back="${first}"]`);
  await back.waitFor();
  assert.ok(Number.parseFloat(await back.evaluate(el => getComputedStyle(el).animationDuration)) < 0.001, 'no turning under reduced motion');
  console.log('ok  reduced motion shows the back at once');

  // The phone (390 px): each row keeps only More (a finger-size button); it opens the same actions as a bottom sheet, which Escape closes.
  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, locale: 'en', hasTouch: true });
  await chooseFrame(phone);
  const small = await phone.newPage();
  await small.goto(url);
  await small.locator('a[data-phone-tab="agents"]').click();
  const more = small.locator('.phone-agents [data-agent-more]').first();
  await more.waitFor();
  const box = await more.boundingBox();
  assert.ok(box && box.width >= 44 && box.height >= 44, `More on the phone is ${box?.width}x${box?.height}`);
  assert.equal(await small.locator('.phone-agents [data-agent-rename]').first().isVisible(), false, 'the row has only More, as before');
  await more.click();
  const sheet = small.locator('[data-agent-sheet]');
  await sheet.waitFor();
  await sheet.locator('[data-agent-back] [data-back-action]').first().waitFor();
  const chip = await sheet.locator('[data-back-action]').first().boundingBox();
  assert.ok(chip && chip.height >= 44, `a sheet action is ${chip?.height}px high`);
  await small.waitForTimeout(300); // the sheet slides in (150 ms) unless motion is reduced
  const edge = await sheet.boundingBox();
  assert.ok(edge && Math.abs(edge.y + edge.height - 844) < 2 && edge.width >= 388, 'the sheet sits at the screen foot, full width');
  if (process.env.AGORA_E2E_AXE) await checkA11y(small, { include: '[data-agent-sheet]', label: 'phone agent sheet' });
  await small.keyboard.press('Escape');
  await sheet.waitFor({ state: 'hidden' });
  await small.waitForFunction(() => document.activeElement?.hasAttribute('data-agent-more'));
  console.log('ok  the phone: More opens the actions as a bottom sheet; Escape closes it and focus returns to More');

  // t-11990: a closed sheet leaves no history entry behind, so Back after it leaves the page as before.
  const sheetEntry = () => small.evaluate(() => !!history.state?.agoraSheet);
  await small.waitForTimeout(50);
  assert.equal(await sheetEntry(), false, 'a sheet closed by Escape takes its history entry back off');
  const here = await small.evaluate(() => location.hash);
  // A swipe down from the grab: a short one springs back, a long one closes the sheet; focus returns to More.
  const swipe = async (dy) => {
    const grab = await sheet.locator('.menu-sheet__grab').boundingBox();
    assert.ok(grab, 'the sheet has its grab');
    const x = grab.x + grab.width / 2, y = grab.y + grab.height / 2;
    await small.mouse.move(x, y);
    await small.mouse.down();
    for (let i = 1; i <= 6; i++) await small.mouse.move(x, y + (dy * i) / 6);
    await small.mouse.up();
  };
  await more.click();
  await sheet.locator('[data-back-action]').first().waitFor();
  await small.waitForTimeout(300);
  await swipe(20);
  await small.waitForTimeout(300);
  assert.equal(await sheet.isVisible(), true, 'a short drag down springs back and keeps the sheet');
  const rest = await sheet.boundingBox();
  assert.ok(rest && Math.abs(rest.y + rest.height - 844) < 2, 'the sheet is back at the screen foot after a short drag');
  await swipe(160);
  await sheet.waitFor({ state: 'hidden' });
  await small.waitForFunction(() => document.activeElement?.hasAttribute('data-agent-more'));
  await small.waitForTimeout(50);
  assert.equal(await sheetEntry(), false, 'a sheet closed by a swipe takes its history entry back off');
  assert.equal(await small.evaluate(() => location.hash), here, 'a swipe keeps the address');
  console.log('ok  the phone: a swipe down from the grab closes the sheet (a short one springs back), and focus returns to More');
  // The phone's Back closes the sheet and stays on the page; the next Back goes where it went before the sheet.
  await more.click();
  await sheet.locator('[data-back-action]').first().waitFor();
  assert.equal(await sheetEntry(), true, 'an open sheet stands on a history entry of its own');
  await small.goBack();
  await sheet.waitFor({ state: 'hidden' });
  assert.equal(await small.evaluate(() => location.hash), here, 'Back closing the sheet keeps the address');
  await small.waitForFunction(() => document.activeElement?.hasAttribute('data-agent-more'));
  assert.equal(await small.locator('.phone-agents [data-agent-more]').first().isVisible(), true, 'Back closing the sheet stays on Agents');
  console.log('ok  the phone: Back closes the sheet, keeps the page and its address, and focus returns to More');
  // t-12015 (agent-272's note 2): a page opened from the open sheet (as an action that opens a page does; this agent's sheet has none)
  // leaves the closed sheet's entry under it. Back from that page steps over it to Agents, and Forward goes to the page again instead
  // of being sent back.
  await more.click();
  await sheet.locator('[data-back-action]').first().waitFor();
  await small.evaluate(() => { location.hash = '#/machines'; });
  await sheet.waitFor({ state: 'hidden' });
  const opened = await small.evaluate(() => location.hash);
  await small.waitForTimeout(50);
  await small.goBack();
  await small.waitForFunction((was) => location.hash === was && !history.state?.agoraSheet, here);
  await small.locator('.phone-agents [data-agent-more]').first().waitFor();
  await small.goForward();
  await small.waitForTimeout(300);
  assert.equal(await small.evaluate(() => location.hash), opened, 'Forward after Back past the closed sheet reaches the page opened from it');
  assert.equal(await sheetEntry(), false, 'Forward does not stop on the closed sheet\'s entry');
  await small.goBack();
  await small.waitForFunction((was) => location.hash === was && !history.state?.agoraSheet, here);
  console.log('ok  the phone: after a page opened from the sheet, Back returns to Agents and Forward reaches that page again');
} finally {
  await browser.close();
  await server.close();
}
