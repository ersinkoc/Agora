// t-5501: measure the real agent pane in a signed-in window with a fake chat agent.
// Build apps/web and agora plus agora-fake-agent, then set PW_DIR and optionally AGORA_SCREENSHOTS.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { goPlace } from './e2e-frame.mjs';
import { startStack } from './browser-harness.mjs';

const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const browser = process.env.E2E_ENGINE ?? 'chromium';
const stack = await startStack({ hostname: 'laptop', fresh: true });
try {
  const { page, run, proj, origin } = stack;
  page.setDefaultTimeout(12000);
  const agentId = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(agentId);
  await page.goto(origin);
  await goPlace(page, 'Agents');
  const agent = page.locator(`button[data-agent-row="laptop/${agentId}"]`);
  await agent.waitFor({ timeout: 15000 });
  if (await agent.getAttribute('aria-pressed') !== 'true') await agent.click();
  const head = page.locator('[data-pane-head]').first();
  await head.waitFor().catch(async error => { console.log((await page.locator('body').innerText()).slice(0, 1000)); throw error; });
  // Use only the signed-out sample. Model the arrival of a branch in the row, then change it in place. The pending request must not move under a finger.
  const guest = await page.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, hasTouch: true });
  try {
    const phone = await guest.newPage();
    await phone.goto(origin + '/#/demo');
    await phone.locator('[data-phone-tab=agents]').click();
    await phone.locator('.phone-agents [data-agent-row=a1]').click();
    await phone.locator('.phone-dock').getByRole('button', { name: 'Review and decide', exact: true }).click();
    const request = phone.locator('.phone-asks .phone-req').first();
    await request.waitFor();
    await phone.evaluate(() => document.fonts.ready);
    const positions = await request.evaluate(card => {
      const row = document.querySelector('.phone__top [data-pane-who-where]');
      const measure = () => [row.getBoundingClientRect().height, card.getBoundingClientRect().top];
      const before = measure();
      if (row.querySelector('[data-pane-who-branch]')) throw Error('expected a folder with no branch yet');
      const item = document.createElement('span');
      item.setAttribute('data-pane-who-branch', '');
      const name = document.createElement('bdi');
      name.className = 'truncate';
      name.textContent = 'main';
      item.append(name);
      row.append(item);
      const arrived = measure();
      name.textContent = 'feature/' + 'long-name-'.repeat(20) + 'checkout';
      const changed = measure();
      item.remove();
      return [before, arrived, changed, measure()];
    });
    assert.ok(positions[0][0] > 0);
    for (const position of positions) assert.deepEqual(position, positions[0], 'the branch never moves the phone request');
    console.log('ok phone request position', positions[0]);
  } finally { await guest.close(); }
  const failures = [];
  for (const width of [1440, 1024, 800]) {
    await page.setViewportSize({ width, height: 900 });
    for (const colorScheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme });
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const layout = await head.evaluate(el => {
        const name = el.querySelector('[data-pane-who-name]');
        const machine = name;
        const labels = [...el.querySelectorAll('.pane-head__word')].filter(word => word.getBoundingClientRect().width > 0).map(word => word.textContent);
        const area = el.closest('[data-pane]');
        const states = area?.querySelectorAll('[data-pane-who-state], [data-state-pill]').length ?? 0;
        return { name: name.textContent, nameWidth: name.clientWidth, nameNeeded: name.scrollWidth, machine: machine?.title, spill: el.scrollWidth - el.clientWidth,
          headWidth: Math.round(el.getBoundingClientRect().width), labels, states };
      });
      console.log(width, colorScheme, JSON.stringify(layout));
      if (width === 1440) {
        for (const selector of ['[data-pane-restart]', '[data-pane-stop]']) {
          const button = head.locator(selector);
          assert.ok(await button.isVisible(), `${selector} stays in the wide head`);
          await button.click({ trial: true });
        }
      }
      if (shots) await page.screenshot({ path: join(shots, `pane-header-${browser}-${width}-${colorScheme}.png`), animations: 'disabled' });
      if (layout.nameNeeded > layout.nameWidth + 1) failures.push(`${width} ${colorScheme}: agent name is clipped`);
      if (layout.spill > 1 || !layout.machine?.toLowerCase().includes('laptop')) failures.push(`${colorScheme}: header spills or machine missing at ${width}`);
      if (width <= 1024 && layout.labels.length) failures.push(`${width} ${colorScheme}: narrow controls still show words`);
      if (layout.states !== 1) failures.push(`${width} ${colorScheme}: expected one state, saw ${layout.states}`);
    }
  }
  assert.deepEqual(failures, []);
  // Test the actual hit target in a narrow pane. Never submit the restart or close confirmation.
  await page.setViewportSize({ width: 1440, height: 900 });
  const menu = page.locator('[data-pane-menu] button[aria-haspopup=menu]:visible').first();
  const actionable = async el => {
    await el.waitFor({ state: 'visible' });
    assert.ok(await el.evaluate(button => {
      const b = button.getBoundingClientRect();
      const bounds = button.closest('[data-pane-head], [data-bar-frame], [role=menu]').getBoundingClientRect();
      return b.width >= 16 && b.left >= bounds.left - 1 && b.right <= bounds.right + 1 &&
        button.contains(document.elementFromPoint(b.x + b.width / 2, b.y + b.height / 2));
    }), 'the button fits and receives the press');
  };
  for (const width of [320, 390, 476, 700]) {
    const style = await page.addStyleTag({ content: `[data-pane], [data-bar-frame] { width: ${width}px !important; }` });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await actionable(menu);
    assert.ok(await head.evaluate(el => el.scrollWidth <= el.clientWidth + 1), 'no horizontal scrollbar');
    assert.match(await head.ariaSnapshot(), /Idle/, 'the state is spoken even where the pill gives way');
    for (const button of await head.locator('[data-pane-view]').all()) {
      const label = await button.locator('.pane-head__word').textContent();
      const count = await button.locator('[data-pane-view-count]').first().textContent({ timeout: 100 }).catch(() => '');
      for (const part of [label, count].filter(Boolean)) {
        assert.ok((await button.getAttribute('title')).includes(part));
        assert.ok((await button.ariaSnapshot()).includes(part));
      }
    }
    for (const [label, target] of [
      ['Search this conversation', '[data-chat-search] input'],
      ['Conversation history', '[role=dialog] input[type=search]'],
      ['Restart…', '[role=alertdialog]'],
      ['Close agent', '[role=alertdialog]'],
    ]) {
      await menu.click();
      const item = page.locator(`[role=menuitem][data-label="${label}"]`);
      await item.scrollIntoViewIfNeeded();
      await actionable(item);
      await item.click();
      await page.locator(target).waitFor();
      if (target === '[role=alertdialog]') assert.match(await page.locator(target + ' h2').innerText(), label.startsWith('Restart') ? /^Restart / : /^Close /);
      await page.keyboard.press('Escape');
      await page.locator(target).waitFor({ state: 'hidden' });
      await page.waitForFunction(() => document.activeElement && document.activeElement !== document.body, null, { timeout: 1500 });
      await actionable(menu);
    }
    console.log('ok', width, 'pane menu, search, history, restart, stop');
    if (shots) await page.screenshot({ path: join(shots, `pane-narrow-${width}.png`) });
    await style.evaluate(el => el.remove());
  }
  // t-12960: a transparent hit area can be cut off by a parent even when its computed size is right.
  if (browser === 'chromium') {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true });
    await page.setViewportSize({ width: 768, height: 900 });
    const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert.ok(shell);
    const row = page.locator(`button[data-agent-row="laptop/${shell}"]`);
    await row.waitFor();
    if (await row.getAttribute('aria-current') !== 'true') await row.click();
    await menu.click();
    const prompt = page.locator('[role=menuitem][data-label="System prompt"]');
    await prompt.scrollIntoViewIfNeeded();
    await actionable(prompt);
    await prompt.click();
    await page.locator('[role=dialog]').waitFor();
    await page.keyboard.press('Escape');
    await page.evaluate(() => document.fonts.ready);
    const targets = await page.locator('[data-pane-head] .pane-head__btn:visible').evaluateAll(buttons =>
      buttons.map(button => {
        const rect = button.getBoundingClientRect();
        const x = Math.round(rect.x + rect.width / 2);
        const y = Math.round(rect.y + rect.height / 2);
        const hit = (dx, dy) => document.elementFromPoint(x + dx, y + dy)?.closest('button') === button;
        return { label: button.title || button.innerText, fits: hit(0, -22) && hit(0, 21) && hit(-12, 0) && hit(11, 0) };
      }));
    assert.ok(targets.length > 1);
    assert.deepEqual(targets.filter(t => !t.fits), [], 'each touch target covers at least 24 by 44 CSS pixels');
  }
} finally {
  await stack.close();
}
