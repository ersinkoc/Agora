// With apps/web's dependencies installed: PW_DIR=<dir containing node_modules/playwright-core> node scripts/e2e-card-editor.mjs
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';
import { chooseFrame } from './e2e-frame.mjs';
import { checkA11y } from './browser-harness.mjs';
import { watchNetwork } from './e2e-network.mjs';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null } });
await server.listen();
const url = `http://127.0.0.1:${server.httpServer.address().port}/#/demo`;
const shots = process.env.AGORA_SCREENSHOTS;
const browser = await launch(pw, { executablePath, args: ['--no-sandbox'] });
const net = watchNetwork(browser);
// One part of the script. Each opens its own contexts and leaves nothing for the next, so a part cut short by a dead network process is
// done again from its start; what it left open is closed first.
const part = (what, run) => net.step(what, run, { again: () => Promise.all(browser.contexts().map(c => c.close().catch(() => {}))) });
const open = page => page.locator('[data-card-themes]').click();
const apply = async page => {
  await page.locator('.card-editor [data-variant=primary]').click();
  await page.locator('.card-editor').waitFor({ state: 'hidden' });
};
const saved = page => page.evaluate(() => JSON.parse(localStorage.getItem('fleet.cardThemes.v1')).custom);
try {
  await part('Appearance and the command', async () => {
  const access = await browser.newPage({ viewport: { width: 1280, height: 900 }, locale: 'en' });
  await chooseFrame(access.context(), 'shell');
  await access.goto(url.replace('#/demo', '#/device/appearance'));
  const settings = access.locator('[data-settings-cards]');
  await settings.click({ timeout: 10000 });
  const search = access.locator('[data-design-search]');
  const filter = access.locator('[data-design-filter]');
  await access.locator('[data-design-pin=git]').click();
  assert.equal(await access.locator('.card-gallery [data-design-pin]').first().getAttribute('data-design-pin'), 'git');
  assert.equal(await access.locator('.card-choice-main[aria-pressed=true]').innerText(), 'Classic');
  await search.fill('remaining context');
  assert.match(await access.locator('[data-preset=headroom] [data-fact=remaining]').innerText(), /58,?000 tokens left/);
  await search.fill('why messages');
  assert.match(await access.locator('[data-preset=pending] [data-fact=wake-reason]').innerText(), /busy/);
  await search.fill('exit code');
  assert.equal(await access.locator('[data-preset=outcome] [data-fact=exit]').count(), 1);
  await search.fill('memory terminals');
  assert.match(await access.locator('[data-preset=resources] [data-fact=memory]').innerText(), /64 MB/);
  await search.fill('session title');
  assert.equal(await access.locator('.card-gallery [data-preset]').count(), 2);
  await filter.selectOption('6');
  assert.equal(await access.locator('.card-gallery [data-preset]').count(), 1);
  assert.equal(await access.locator('[data-preset=dossier]').count(), 1);
  await search.fill('unmatched-query');
  assert.equal(await access.locator('.card-gallery [data-preset]').count(), 0);
  await access.locator('[data-clear-designs]').click();
  await access.locator('[data-preset=minimal]').click();
  await access.locator('[data-design-name]').fill('Studio');
  await filter.selectOption('mine');
  assert.equal(await access.locator('.card-gallery [data-preset]').count(), 1);
  await search.fill('Studio');
  assert.equal(await access.locator('[data-preset=minimal]').getAttribute('aria-pressed'), 'true');
  await access.locator('[data-card-compare]').click();
  assert.equal(await access.locator('[data-compare-side="0"]').inputValue(), 'minimal');
  assert.equal(await access.locator('[data-compare-side="1"]').inputValue(), 'git');
  assert.match(await access.locator('[data-extra-fields="1"]').innerText(), /Git branch/);
  assert.equal(await access.locator('.card-compare-samples .card-preview').count(), 4);
  await access.locator('[data-compare-width]').selectOption('220');
  assert.ok(await access.locator('.card-compare-samples').first().evaluate(el => el.clientWidth <= 220));
  await access.locator('[data-compare-side="0"]').selectOption('outcome');
  await access.locator('[data-compare-side="1"]').selectOption('resources');
  assert.equal(await access.locator('.card-compare-samples [data-fact=exit]').count(), 1);
  assert.equal(await access.locator('.card-compare-samples [data-fact=memory]').count(), 2);
  assert.equal(await access.locator('.card-compare-samples [data-fact=terminals] .card-count:visible').first().innerText(), '8');
  assert.equal(await access.locator('.card-compare-samples [data-state=failed]').count(), 2);
  if (shots) {
    mkdirSync(shots, { recursive: true });
    for (const scheme of ['light', 'dark']) {
      await access.emulateMedia({ colorScheme: scheme });
      await access.locator('.card-compare').screenshot({ path: join(shots, `cards-results-${scheme}.png`) });
    }
  }
  await access.locator('[data-compare-side="1"]').selectOption('git');
  await access.locator('[data-compare-choose="1"]').click();
  assert.equal(await access.locator('[data-preset=git]').getAttribute('aria-pressed'), 'true');
  await access.locator('[data-preset=minimal]').click();
  assert.equal(await access.locator('[data-design-name]').inputValue(), 'Studio');
  await access.locator('[data-design-pin=minimal]').click();
  await apply(access);
  assert.match(await access.locator('#settings-appearance').innerText(), /Studio/);
  await access.keyboard.press('Control+k');
  await access.locator('.palette__input').fill('Agent card designs', { timeout: 5000 });
  await access.getByRole('option', { name: 'Agent card designs', exact: true }).click({ timeout: 5000 });
  await access.locator('.card-editor').waitFor({ timeout: 5000 });
  assert.equal(await access.locator('[data-design-name]').inputValue(), 'Studio');
  await filter.selectOption('pinned');
  const pins = access.locator('.card-gallery [data-design-pin]');
  assert.equal(await pins.count(), 2);
  assert.match(await pins.first().getAttribute('data-design-pin'), /^user-/);
  await access.locator('[data-design-pin=git]').click();
  assert.equal(await pins.count(), 1);
  await access.keyboard.press('Escape');
  await settings.click();
  await filter.selectOption('pinned');
  assert.equal(await pins.count(), 2);
  await access.keyboard.press('Escape');
  await access.close();
  });
  await part('the row menu', async () => {
  const quick = await browser.newPage({ viewport: { width: 1280, height: 840 }, locale: 'en' });
  await chooseFrame(quick.context(), 'shell');
  await quick.goto(url);
  const row = quick.locator('[data-agent-row=a8]').first();
  const design = quick.locator('[data-row-design=a8]');
  const openRow = async () => {
    await row.hover();
    await row.locator('..').locator('[data-agent-actions] [aria-haspopup=menu]').click();
    await quick.getByRole('menuitem', { name: 'Choose card design' }).click();
    await design.waitFor({ timeout: 5000 });
    assert.equal(await design.locator('[data-target-clear], [data-card-subject]').count(), 0);
  };
  await openRow();
  await design.locator('[data-card-target=agent]').selectOption('delivery');
  assert.equal(await design.locator('.card-target-preview [data-frame=panel]').count(), 1);
  await quick.keyboard.press('Escape');
  await design.waitFor({ state: 'hidden' });
  assert.equal(await row.getAttribute('data-frame'), null);
  await openRow();
  await design.locator('[data-card-target=project]').selectOption('watch');
  await design.locator('[data-card-target=agent]').selectOption('delivery');
  if (shots) {
    mkdirSync(shots, { recursive: true });
    for (const scheme of ['light', 'dark']) {
      await quick.emulateMedia({ colorScheme: scheme });
      await design.screenshot({ path: join(shots, `cards-quick-${scheme}.png`) });
    }
  }
  await design.locator('[data-target-confirm]').click();
  await design.waitFor({ state: 'hidden' });
  await quick.reload();
  await quick.locator('[data-agent-row=a8][data-frame=panel]').first().waitFor({ timeout: 10000 });
  assert.equal(await quick.locator('[data-agent-row=a1]').first().getAttribute('data-frame'), 'stripe');
  assert.equal(await quick.evaluate(() => JSON.parse(localStorage.getItem('fleet.cardThemes.v1')).selected), 'classic');
  await quick.close();
  console.log('ok  row menu targets the chosen agent, cancels and applies without changing the default');
  console.log('ok  Appearance opens the editor and reflects the design, command opens the same design');
  });
  await part('two tabs', async () => {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en' });
  await chooseFrame(ctx);
  const a = await ctx.newPage(), b = await ctx.newPage();
  for (const [page, name] of [[a, 'First'], [b, 'Second']]) {
    await page.goto(url);
    await open(page);
    await page.locator('[data-preset=minimal]').click();
    await page.locator('[data-design-name]').fill(name);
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
  await checkA11y(a, { include: '.card-editor', label: 'the card design editor', themes: ['dark', 'light'] });
  await a.getByRole('button', { name: 'Save a copy' }).click();
  await a.locator('.card-editor').waitFor({ state: 'hidden' });
  assert.equal((await saved(a)).length, 3);
  await open(a);
  await a.locator('[data-preset=dossier]').click();
  await a.locator('[data-preview-source]').selectOption({ index: 1 });
  await a.locator('[data-card-compare]').click();
  await a.locator('[data-compare-source]').selectOption('a8');
  await a.locator('[data-compare-side="1"]').selectOption('spine');
  await a.locator('[data-compare-side="1"]').selectOption('outcome');
  await a.locator('[data-compare-source]').selectOption('a7');
  assert.match(await a.locator('.card-compare-samples [data-fact=exit]').innerText(), /1/);
  await a.locator('[data-compare-source]').selectOption('a8');
  await a.locator('[data-compare-side="1"]').selectOption('spine');
  const names = await a.locator('.card-compare-samples [data-fact=name]').allInnerTexts();
  assert.equal(names.length, 2);
  assert.equal(names[0], names[1]);
  await a.keyboard.press('Escape');
  assert.equal(await a.locator('[data-preset=dossier]').getAttribute('aria-pressed'), 'true');
  const undo = a.locator('[data-card-undo]');
  const redo = a.locator('[data-card-redo]');
  const firstLine = () => a.locator('.card-slot').first().innerText();
  const original = await firstLine();
  const second = await a.locator('.card-slot').nth(3).innerText();
  assert(await undo.isDisabled());
  assert(await a.locator('[data-move-line="-1"]').first().isDisabled());
  assert(await a.locator('[data-move-line="1"]').last().isDisabled());
  await a.locator('[data-move-line="1"]').first().click();
  assert.equal(await firstLine(), second);
  await a.locator('[data-preset=spine]').click();
  assert(await undo.isDisabled());
  await a.locator('[data-preset=dossier]').click();
  await undo.click();
  assert.equal(await firstLine(), original);
  await redo.click();
  assert.equal(await firstLine(), second);
  await a.getByRole('button', { name: 'Reset edits', exact: true }).click();
  assert.equal(await firstLine(), original);
  await undo.click();
  assert.equal(await firstLine(), second);
  await a.locator('[data-move-line="-1"]').nth(1).click();
  assert.equal(await firstLine(), original);
  assert(await redo.isDisabled());
  await a.locator('[data-design-name]').pressSequentially('Testing');
  await undo.click();
  assert.equal(await a.locator('[data-design-name]').inputValue(), '');
  await undo.click();
  await undo.click();
  assert(await undo.isDisabled());
  assert.equal(await firstLine(), original);
  console.log('ok  move lines, per-design undo, redo, reset, grouped name and fresh branch');
  // t-11470 step 1: the aura and ring frames and the agent-colour fill are offered, and the preview card draws them with the agent's own edge colour.
  const frameBefore = await a.locator('[data-card-option=frame]').inputValue();
  const fillBefore = await a.locator('[data-card-option=fill]').inputValue();
  await a.locator('[data-card-option=frame]').selectOption('aura');
  await a.locator('[data-card-option=fill]').selectOption('agent-colour');
  const drawn = a.locator('.card-preview-area .card-preview[data-frame=aura][data-fill=agent-colour]').first();
  await drawn.waitFor({ timeout: 5000 });
  assert(/--agent-edge:/.test(await drawn.getAttribute('style') ?? ''), 'the preview card carries its agent edge colour');
  await a.locator('[data-card-option=frame]').selectOption('ring');
  await a.locator('.card-preview-area .card-preview[data-frame=ring]').first().waitFor({ timeout: 5000 });
  await a.locator('[data-card-option=frame]').selectOption(frameBefore);
  await a.locator('[data-card-option=fill]').selectOption(fillBefore);
  console.log('ok  aura and ring frames and the agent fill are offered and drawn');
  // t-11470 step 2: density. One line shows the first line only; rich adds the activity strip.
  const densityBefore = await a.locator('[data-card-option=density]').inputValue();
  await a.locator('[data-card-option=density]').selectOption('compact');
  const oneLine = a.locator('.card-preview-area .card-preview [data-density=compact]').first();
  await oneLine.waitFor({ timeout: 5000 });
  assert.equal(await oneLine.locator('.card-line:visible:not([data-request])').count(), 1, 'a one-line card shows its first line only');
  await a.locator('[data-card-option=density]').selectOption('rich');
  await a.locator('.card-preview-area .card-preview [data-activity]').first().waitFor({ timeout: 5000 });
  assert(await a.locator('.card-preview-area .card-preview [data-activity]').first().getAttribute('aria-label'), 'the strip says what it shows');
  await a.locator('[data-card-option=density]').selectOption(densityBefore);
  console.log('ok  one-line and rich densities draw');
  await a.locator('[data-card-option=spacing]').selectOption('roomy');
  await a.locator('[data-card-option=featured]').selectOption('model');
  await a.locator('[data-design-name]').fill('Portable');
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
    assert.equal(await a.locator('[data-design-name]').inputValue(), 'Portable');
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
  await a.locator('[data-card-states]').click();
  await checkA11y(a, { include: '.card-states', label: 'the card design editor: layouts by state', themes: ['dark', 'light'] });
  for (let i = 0; i < 40; i++) {
    await a.keyboard.press('Tab');
    assert.ok(await a.evaluate(() => !!document.activeElement?.closest('.card-states')), 'Tab stays inside the layouts by state');
  }
  await a.locator('[data-card-suggest]').click();
  await a.locator('[data-card-confirm]').click();
  await apply(a);
  await a.reload();
  await a.locator('[data-agent-row][data-state=working][data-frame=stripe]').first().waitFor({ timeout: 10000 });
  const rows = await a.locator('[data-agent-row]').evaluateAll(list => list.map(el => [el.dataset.state, el.dataset.frame]));
  const frames = { working: 'stripe', 'needs-you': 'stripe', idle: 'plain', finished: 'ticket', unknown: 'ticket' };
  for (const [state, frame] of rows) assert.equal(frame, frames[state]);
  assert.ok(new Set(rows.map(([state]) => state)).size >= 2);
  await open(a);
  await a.locator('[data-card-states]').click();
  await a.locator('[data-card-clear]').click();
  await a.keyboard.press('Escape');
  await a.locator('[data-card-states]').click();
  assert.equal(await a.locator('[data-card-state=idle]').inputValue(), 'minimal');
  await a.locator('[data-card-clear]').click();
  await a.locator('[data-card-confirm]').click();
  await apply(a);
  await a.locator('[data-agent-row][data-state=working][data-frame=ticket]').first().waitFor();
  console.log('ok  state layouts after reload, cancel, reset', rows.length, 'rows');
  await open(a);
  await a.locator('[data-card-targets]').click();
  const subject = a.locator('[data-card-subject]');
  await subject.selectOption('a1');
  for (const [kind, design] of [['machine', 'minimal'], ['project', 'board'], ['agent', 'watch']]) {
    await a.locator(`[data-card-target=${kind}]`).selectOption(design);
  }
  assert.equal(await a.locator('.card-target-preview [data-frame=stripe]').count(), 1);
  if (shots) {
    mkdirSync(shots, { recursive: true });
    for (const scheme of ['light', 'dark']) {
      await a.emulateMedia({ colorScheme: scheme });
      await a.locator('.card-targets').screenshot({ path: join(shots, `cards-targets-${scheme}.png`) });
    }
  }
  await subject.selectOption('a8');
  assert.equal(await a.locator('[data-card-target=project]').inputValue(), 'board');
  assert.equal(await a.locator('[data-card-target=machine]').inputValue(), '');
  assert.equal(await a.locator('.card-target-preview [data-frame=panel]').count(), 1);
  await a.locator('[data-target-confirm]').click();
  await apply(a);
  await a.reload();
  await a.locator('[data-agent-row=a1][data-frame=stripe]').first().waitFor({ timeout: 10000 });
  await a.locator('[data-agent-row=a8][data-frame=panel]').first().waitFor({ timeout: 10000 });
  await open(a);
  await a.locator('[data-card-targets]').click();
  await a.locator('[data-target-clear]').click();
  await a.locator('[data-target-confirm]').click();
  await apply(a);
  assert.equal(await a.evaluate(() => JSON.parse(localStorage.getItem('fleet.cardThemes.v1')).targets), undefined);
  console.log('ok  agent overrides, projects across machines, save, reload, clear');
  await open(a);
  await a.evaluate(() => { Storage.prototype.setItem = () => { throw new DOMException('Full', 'QuotaExceededError'); }; });
  await a.locator('.card-editor [data-variant=primary]').click();
  await a.locator('.card-editor [role=alert]').waitFor();
  await ctx.close();
  console.log('ok  two tabs, cancelled deletion, reload, copy and failed write');
  });

  for (const scheme of ['light', 'dark']) await part(`${scheme} phone`, async () => {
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
    const move = phone.locator('[data-move-line="1"]').first();
    await move.tap();
    assert.ok(await move.evaluate(el => el.clientWidth >= 44 && el.clientHeight >= 44));
    await move.evaluate(el => el.scrollIntoView({ block: 'center' }));
    if (shots) await phone.screenshot({ path: join(shots, `cards-lines-${scheme}.png`) });
    await phone.locator('[data-card-undo]').tap();
    assert(await phone.locator('[data-card-undo]').isDisabled());
    await phone.locator('[data-design-search]').fill('oturum basligi');
    await phone.locator('[data-design-filter]').selectOption('3');
    assert.equal(await phone.locator('.card-gallery [data-preset]').count(), 1);
    assert.equal(await phone.locator('[data-preset=session]').count(), 1);
    assert.ok(await phone.locator('.card-gallery').evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await phone.locator('[data-design-pin=session]').click();
    assert.equal(await phone.locator('[data-design-pin=session]').getAttribute('data-pinned'), 'true');
    if (shots) await phone.screenshot({ path: join(shots, `cards-search-${scheme}.png`) });
    await phone.locator('[data-clear-designs]').click();
    assert.equal(await selected.getAttribute('data-preset'), 'dossier');
    await phone.locator('[data-card-compare]').click();
    await phone.locator('[data-compare-width]').selectOption('390');
    assert.ok(await phone.locator('.card-compare-grid').evaluate(el => el.scrollWidth <= el.clientWidth + 1 &&
      el.children[0].getBoundingClientRect().bottom <= el.children[1].getBoundingClientRect().top));
    if (shots) await phone.screenshot({ path: join(shots, `cards-compare-${scheme}.png`) });
    await phone.keyboard.press('Escape');
    await phone.locator('[data-card-states]').click();
    await phone.locator('[data-card-suggest]').click();
    assert.equal(await phone.locator('.card-state-row[data-assigned=true]').count(), 4);
    await phone.locator('[data-card-state=working]').selectOption('delivery');
    assert.equal(await phone.locator('.card-states [data-state=working][data-frame=panel]').count(), 1);
    assert.ok(await phone.locator('.card-states').evaluate(el => el.scrollWidth <= el.clientWidth + 1 &&
      el.querySelector('[data-card-confirm]').getBoundingClientRect().bottom <= innerHeight));
    if (shots) await phone.screenshot({ path: join(shots, `cards-states-${scheme}.png`) });
    assert.ok(await phone.locator('.card-states').evaluate(el => {
      const last = el.querySelector('[data-card-state=unknown]');
      last.scrollIntoView({ block: 'end', behavior: 'instant' });
      return last.getBoundingClientRect().bottom <= el.querySelector('[data-card-confirm]').getBoundingClientRect().top;
    }));
    await phone.keyboard.press('Escape');
    await phone.locator('[data-card-targets]').click();
    assert.ok(await phone.locator('.card-targets').evaluate(el => el.scrollWidth <= el.clientWidth + 1 &&
      el.querySelector('[data-target-confirm]').getBoundingClientRect().bottom <= innerHeight));
    await phone.keyboard.press('Escape');
    await phone.setViewportSize({ width: 320, height: 860 });
    await phone.locator('[data-preset=headroom]').click();
    await phone.locator('[data-preview-source]').selectOption('');
    const remaining = phone.locator('.card-preview-area [data-fact=remaining] bdi');
    assert.equal(await remaining.count(), 2);
    assert.ok(await remaining.evaluateAll(labels => labels.every(el => el.clientWidth > 0 && el.scrollWidth <= el.clientWidth + 1)));
    if (shots) await phone.screenshot({ path: join(shots, `cards-remaining-${scheme}.png`) });
    await phone.setViewportSize({ width: 390, height: 820 });
    await phone.locator('[data-preset=dossier]').click();
    if (engine === 'chromium') {
      await phone.emulateMedia({ forcedColors: 'active' });
      assert.equal(await selected.evaluate(el => getComputedStyle(el).outlineStyle), 'double');
      if (shots) await phone.screenshot({ path: join(shots, `cards-forced-${scheme}.png`) });
    }
    await phone.close();
    console.log(`ok  ${scheme} phone gallery and selection`);
  });

  // t-11470 step 5 (ADR-0113 amendment of 2026-12-20): "Follow the theme". The starters Aurora (dark) and Lagoon (light) suggest a card
  // look; a theme with none (the built-in Dark) keeps Classic's rows. The choice is applied, kept across a reload, drawn from the first
  // frame, and a design set for an agent still wins over it.
  for (const [scheme, starter, frame, fill] of [['dark', 'aurora', 'aura', 'tinted'], ['light', 'lagoon', 'plain', 'agent-colour']]) await part(`${scheme} follow the theme`, async () => {
    const follow = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en', colorScheme: scheme });
    await chooseFrame(follow, 'shell');
    const page = await follow.newPage();
    await page.goto(url);
    await open(page);
    await page.locator('[data-design-theme]').click();
    // The built-in theme suggests none: the editor says so, and applying it keeps Classic's rows.
    assert.equal(await page.locator('[data-theme-design] [data-frame]').count(), 0);
    assert.equal(await page.locator('[data-design-theme]').evaluate(el => el.closest('.card-choice').querySelector('[data-design-pin]')), null);
    await apply(page);
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('fleet.cardThemes.v1')).selected), 'theme');
    assert.equal(await page.locator('[data-agent-row][data-frame]').count(), 0);
    // The starter is chosen for this scheme: from its first frame after a reload every row draws its look.
    await page.evaluate(([s, id]) => localStorage.setItem('agora.theme.choice.v1', JSON.stringify({ [s]: `starter-${id}` })), [scheme, starter]);
    await page.addInitScript(() => new MutationObserver((_, o) => {
      const r = document.querySelector('[data-agent-row]');
      if (r) { window.firstRow = r.dataset.frame ?? 'classic'; o.disconnect(); }
    }).observe(document, { subtree: true, childList: true }));
    await page.reload();
    await page.locator('[data-agent-row]').first().waitFor();
    assert.equal(await page.evaluate(() => window.firstRow), frame);
    const looks = await page.locator('[data-agent-row]').evaluateAll(rows => rows.map(r => `${r.dataset.frame}/${r.dataset.fill}/${r.dataset.logo}`));
    assert.ok(looks.length > 2 && looks.every(l => l === `${frame}/${fill}/small`), looks.join());
    await open(page);
    await page.locator('[data-design-theme]').click();
    assert.equal(await page.locator('[data-theme-design] [data-frame]').getAttribute('data-frame'), frame);
    if (shots) await page.screenshot({ path: join(shots, `cards-follow-${starter}.png`) });
    await page.keyboard.press('Escape');
    // A design set for one agent comes first.
    const first = page.locator('[data-agent-row]').first();
    const id = await first.getAttribute('data-agent-row');
    await page.evaluate(([agent]) => {
      const prefs = JSON.parse(localStorage.getItem('fleet.cardThemes.v1'));
      localStorage.setItem('fleet.cardThemes.v1', JSON.stringify({ ...prefs, targets: { [`agent/${agent}`]: 'git' } }));
    }, [id]);
    await page.reload();
    await page.locator(`[data-agent-row="${id}"]`).waitFor();
    assert.notEqual(await page.locator(`[data-agent-row="${id}"]`).getAttribute('data-frame'), frame);
    assert.equal(await page.locator(`[data-agent-row]:not([data-agent-row="${id}"])`).first().getAttribute('data-frame'), frame);
    // The phone's Agents list at 390 px follows it too, and every card keeps to its row.
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(url.replace('#/demo', '#/agents'));
    await page.locator('.phone-agents [data-agent-row]').first().waitFor();
    const phoneLooks = await page.locator('.phone-agents [data-agent-row]').evaluateAll(rows => rows.map(r => r.dataset.frame));
    assert.ok(phoneLooks.filter(f => f === frame).length >= phoneLooks.length - 1, phoneLooks.join());
    assert.ok(await page.locator('.phone-agents [data-agent-row]').evaluateAll(rows => rows.every(r => r.scrollWidth <= r.clientWidth + 1)));
    if (shots) await page.screenshot({ path: join(shots, `cards-follow-${starter}-phone.png`) });
    await follow.close();
    console.log(`ok  ${scheme} follow the theme: ${starter}, first frame, reload, an agent's design first`);
  });
} finally {
  await browser.close();
  await server.close();
}
