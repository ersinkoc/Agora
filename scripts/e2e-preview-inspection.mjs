// Synthetic Preview app served through the disposable hub and node. See browser-harness.mjs for prerequisites.
// AGORA_PREVIEW_SEND_PROOF=1 also sends reviewed feedback through the current node to agora-fake-agent.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { mkdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const sdk = new Map(['inspector.mjs', 'element.mjs', 'protocol.mjs'].map((name) =>
  [`/sdk/${name}`, readFileSync(new URL(`../packages/preview-inspector/${name}`, import.meta.url))]));
const layout = JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'preview', panel: 'preview' } }, focus: 'preview', touched: true });
const proveSend = process.env.AGORA_PREVIEW_SEND_PROOF === '1';
let stack;
const server = createServer((request, response) => {
  const path = new URL(request.url, 'http://localhost').pathname;
  if (sdk.has(path)) {
    response.writeHead(200, { 'content-type': 'text/javascript' });
    response.end(sdk.get(path));
    return;
  }
  response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
  response.end(`<!doctype html><meta charset="utf-8"><title>Widget workshop</title>
    <body style="font: 16px system-ui; padding: 2rem; background: #f7f8fb; color: #233143">
    <main><h1>Widget workshop</h1>
      <p>Changes here are only for your local preview.</p>
      <button id="submit" type="button" value="value-must-not-leak">Save widget</button>
      <span id="save-count" role="status">0</span>
      <a href="/changed?q=fixture#fragment" id="route">Next page</a>
      <form><label>Private fixture <input type="password" value="secret-fixture"></label></form>
      <section id="card">Visible heading<span hidden>hidden-fixture</span><span aria-hidden="true">aria-fixture</span>
        <div contenteditable>editable-fixture</div></section>
      <button id="dispose" type="button">Dispose inspector</button>
    </main>
    <script type="module">
      import { installPreviewInspector } from '/sdk/inspector.mjs';
      const dispose = ${path === '/ordinary' ? '() => {}' : `installPreviewInspector({ parentOrigin: ${JSON.stringify(stack?.origin)} })`};
      const count = document.querySelector('#save-count');
      document.querySelector('#submit').addEventListener('click', () => count.textContent = Number(count.textContent) + 1);
      document.querySelector('#route').addEventListener('click', (event) => {
        event.preventDefault();
        history.pushState(null, '', '/changed?q=fixture#fragment');
      });
      document.querySelector('#dispose').addEventListener('click', dispose);
      // Wait until the parent has handled the iframe load that invalidates older selections.
      window.addEventListener('load', () => setTimeout(() => { document.body.dataset.ready = 'true'; }, 0), { once: true });
    </script>`);
});

if (process.env.AGORA_REMOTE_ORIGIN) throw new Error('This proof needs a disposable local stack.');
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
try {
  stack = await startStack(proveSend ? { nodePolicy: 'signed_commands = agent.prompt_bound\n' } : {});
  const { page, origin, errors } = stack;
  const agentId = proveSend ? stack.run(['agent', 'start', 'fake-adapter', '--cwd', stack.proj]).match(/agent-\d+/)?.[0] : undefined;
  if (proveSend) assert.ok(agentId, 'the synthetic adapter starts');
  const port = server.address().port;
  await page.goto(`${origin}/#/`);
  // Written once as the reloaded page starts, before the window reads it (as e2e-pane-composer, 191fa2455): the page open now may save
  // its own layout after a write made from here on a slow runner. Top frame only; later loads keep what the page saved.
  await page.addInitScript((value) => {
    try {
      if (window !== window.top || sessionStorage.getItem('e2e.layout-seeded')) return;
      localStorage.setItem('agora.workspace.v1', value);
      sessionStorage.setItem('e2e.layout-seeded', '1');
    } catch { /* an opaque frame has no storage */ }
  }, layout);
  await page.reload();
  const pane = page.locator('.preview-pane');
  await pane.getByText('Open a port manually', { exact: true }).click();
  const form = pane.getByRole('form', { name: 'Open a port manually' });
  await form.getByRole('textbox', { name: 'Port' }).fill(String(port));
  await form.getByRole('button', { name: 'Open', exact: true }).click();
  const frame = page.frameLocator('iframe.preview-frame');
  const app = frame.locator('[data-ready=true]');
  await app.waitFor();
  const src = await page.locator('iframe.preview-frame').getAttribute('src');
  assert.notEqual(new URL(src).origin, origin);
  const select = pane.getByRole('button', { name: 'Select an element' });
  const button = frame.getByRole('button', { name: 'Save widget' });
  const exact = pane.getByRole('textbox', { name: 'Exact feedback' });
  const instruction = pane.getByRole('textbox', { name: 'What should change?' });
  // The pane asks the page whether it carries the inspector when it loads: Select element is quiet (aria-disabled) until it answers.
  // A page with the inspector: the button acts (no aria-disabled) once the page answered.
  await page.waitForFunction(() => [...document.querySelectorAll('button')].some((b) => b.textContent?.trim() === 'Select an element' && !b.hasAttribute('aria-disabled') && b.getAttribute('aria-pressed') === 'false' && !b.className.includes('ghost')), undefined, { timeout: 8000 });
  // The inspector answers at most 10 messages a second (protocol.mjs) and a selection costs three, so selections start 500 ms apart:
  // faster than any person, and never the eleventh message, which it leaves unanswered.
  let armed = 0;
  const arm = async () => {
    await page.waitForTimeout(Math.max(0, armed + 500 - Date.now()));
    armed = Date.now();
    await select.click();
    await pane.getByText('Pick an element in the preview.', { exact: false }).waitFor();
    await app.evaluate((el, parentOrigin) => {
      for (let i = 0; i < 12; i++) el.ownerDocument.defaultView.parent.postMessage({ type: 'dev:hot-update', i }, parentOrigin);
    }, origin);
  };

  // Faster than the page answers: the window says so, the page is not taken for one without the inspector, and the next click works.
  await page.waitForTimeout(1300);
  const quick = async () => page.evaluate(async () => {
    const b = [...document.querySelectorAll('button')].find((x) => x.textContent?.trim() === 'Select an element');
    for (let i = 0; i < 40; i++) { b.click(); await new Promise((done) => setTimeout(done, 15)); }
  });
  await quick();
  await pane.getByText('Too many at once. Try again.').waitFor({ timeout: 5000 });
  assert.equal(await pane.getByText('This page cannot select an element.').count(), 0);
  await page.waitForTimeout(1300);
  await select.click();
  await pane.getByText('Pick an element in the preview.', { exact: false }).waitFor({ timeout: 5000 });
  await select.click();
  armed = Date.now() + 800;
  console.log('ok   selecting too fast says so, and the next click works');
  await button.click();
  assert.equal(await frame.locator('#save-count').innerText(), '1');
  await arm();
  await button.hover();
  await frame.locator('[style*="pointer-events: none"]').waitFor({ state: 'visible' });
  await button.click();
  await exact.waitFor();
  assert.equal(await frame.locator('#save-count').innerText(), '1');
  assert.equal(await instruction.evaluate((el) => el === document.activeElement), true);
  await instruction.fill('Use the short button label.\nKeep the existing layout.');
  assert.match(await exact.inputValue(), /Use the short button label\.\nKeep the existing layout/);
  assert.match(await exact.inputValue(), /"text": "Save widget"/);
  assert.equal(await pane.locator('.preview-review-selected bdi').textContent(), 'Save widget');
  assert.doesNotMatch(await exact.inputValue(), /value-must-not-leak|secret-fixture|hidden-fixture/);
  await pane.getByRole('checkbox', { name: 'Include the page’s text' }).uncheck();
  assert.doesNotMatch(await exact.inputValue(), /Save widget|"text":/);
  assert.equal(await pane.locator('.preview-review-selected bdi').count(), 0);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      writeText: async (text) => { window.syntheticCopy = text; },
    } });
  });
  assert.equal(await page.evaluate(() => window.syntheticCopy), undefined);
  await pane.getByRole('button', { name: 'Copy feedback' }).click();
  await pane.getByText('Feedback copied.').waitFor();
  assert.equal(await page.evaluate(() => window.syntheticCopy), await exact.inputValue());

  const shots = process.env.AGORA_SCREENSHOTS;
  const capture = async (size) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((value) => document.documentElement.dataset.theme === value, theme);
      await page.screenshot({ path: join(shots, `preview-inspection-${size}-${theme}.png`), animations: 'disabled' });
    }
  };
  // A phone reaches Preview as a person does: the top bar's More, then its Preview row (the phone bar has no Tools menu since S7a). A
  // window already at #/preview (a later pass) opens on the panel itself.
  const openPhonePreview = async () => {
    await page.locator('.phone-preview, [data-phone-more-link]').first().waitFor();
    if (await page.locator('.phone-preview').count()) return;
    await page.locator('[data-phone-more-link]').click();
    await page.locator('[data-phone-more] [data-more-row]').filter({ hasText: 'Preview' }).click();
    await page.locator('.phone-preview').waitFor();
  };
  // Escape keeps the user's words separate from page text and any subsequent selection.
  const escaped = pane.locator('[data-preview-note]');
  const checkEscape = async (size) => {
    const text = await instruction.inputValue();
    await instruction.press('Escape');
    await escaped.locator('summary').click({ timeout: 5000 });
    const copy = escaped.getByRole('textbox');
    assert.equal(await copy.inputValue(), text);
    assert.ok(await copy.evaluate(el => el.readOnly));
    await copy.focus();
    assert.ok(await copy.evaluate(el => el.selectionStart === 0 && el.selectionEnd === el.value.length));
    assert.equal(await exact.count(), 0);
    assert.equal(await pane.locator('.preview-review-selected').count(), 0);
    await capture(size);
    await escaped.locator('summary').click();
    await arm();
    await button.click();
    await exact.waitFor();
    assert.equal(await instruction.inputValue(), '');
    assert.ok(!(await exact.inputValue()).includes(text));
    await instruction.fill(text);
  };
  await checkEscape('note-wide');
  await instruction.fill('Explicitly cancelled.');
  await pane.getByRole('button', { name: 'Cancel', exact: true }).click();
  await escaped.locator('summary').click();
  assert.doesNotMatch(await escaped.getByRole('textbox').inputValue(), /Explicitly cancelled/);
  await escaped.getByRole('button', { name: 'Forget note' }).click();
  await escaped.waitFor({ state: 'detached' });
  await arm();
  await button.click();
  await instruction.fill('Use the short button label.\nKeep the existing layout.');
  if (shots) {
    await pane.getByRole('checkbox', { name: 'Include the page’s text' }).check();
    await capture('wide');
    await page.setViewportSize({ width: 390, height: 844 });
    // The width change invalidates the first review. On phones the Preview tool is a full-screen panel.
    await openPhonePreview();
    await pane.getByRole('button', { name: 'View', exact: true }).click();
    await app.waitFor();
    await arm();
    await button.click();
    await exact.waitFor();
    await instruction.fill('Make this label shorter.');
    await capture('phone');
    await checkEscape('note-phone');
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.reload();
    await pane.getByRole('button', { name: 'View', exact: true }).click();
    await app.waitFor();
  }

  if (!(await exact.isVisible())) {
    await arm();
    await button.click();
    await exact.waitFor();
    await instruction.fill('Retain the note while I navigate.');
  }
  const retained = await instruction.inputValue();
  await frame.locator('#route').click();
  await pane.getByText('The preview changed. Select an element again to restore page context.').waitFor();
  assert.equal(await instruction.inputValue(), retained);
  assert.equal(await exact.count(), 0);

  await arm();
  await button.focus();
  await page.keyboard.press('Escape');
  await pane.getByText('Pick an element in the preview.', { exact: false }).waitFor({ state: 'hidden' });
  await button.click();
  await arm();
  await button.focus();
  const previous = await frame.locator('#save-count').innerText();
  await page.keyboard.press('Space');
  await exact.waitFor();
  assert.equal(await frame.locator('#save-count').innerText(), previous);
  assert.match(await exact.inputValue(), /"path": "\/changed"/);
  assert.doesNotMatch(await exact.inputValue(), /q=fixture|#fragment/);
  await pane.getByRole('button', { name: 'Switch app', exact: true }).click();
  assert.equal(await instruction.inputValue(), retained);
  assert.equal(await exact.count(), 0);
  await pane.getByRole('button', { name: 'View', exact: true }).click();
  await app.waitFor();
  await pane.getByRole('button', { name: 'Cancel', exact: true }).click();

  await arm();
  await frame.locator('#card').click({ position: { x: 2, y: 2 } });
  await exact.waitFor();
  await pane.getByRole('checkbox', { name: 'Include the page’s text' }).check();
  assert.match(await exact.inputValue(), /Visible heading/);
  assert.doesNotMatch(await exact.inputValue(), /hidden-fixture|aria-fixture|editable-fixture/);
  await frame.locator('#dispose').click();
  await pane.getByText('The app stopped its selection tool.').waitFor();

  const address = pane.getByRole('textbox', { name: 'Address' });
  const showSetup = async () => {
    await address.fill('/ordinary');
    await address.press('Enter');
    await app.waitFor();
    // A page without the inspector: the button stays (the steps stay reachable) but is quiet, and says why.
    // Does nothing while the probe runs (aria-disabled); once the page did not answer (about 3 s) it works again, quiet, with the title
    // that says why, and leads to the note and the steps.
    await page.waitForFunction(() => [...document.querySelectorAll('button:not([aria-disabled])')].some((b) => b.title === 'This page cannot select an element.'), undefined, { timeout: 8000 });
    await select.click();
    const note = pane.getByText('This page cannot select an element.', { exact: true }).and(page.getByRole('status'));
    await note.waitFor();
    await pane.getByText('How to enable').focus();
    await page.keyboard.press('Enter');
    await pane.getByText(`installPreviewInspector({ parentOrigin: ${JSON.stringify(origin)} })`, { exact: true }).waitFor();
    // One line with a dismiss; it comes back on the next try, and a reload of the page clears it.
    await pane.getByRole('button', { name: 'Dismiss' }).click();
    await note.waitFor({ state: 'detached' });
    await select.click();
    await note.waitFor();
    await pane.getByRole('button', { name: 'Reload' }).click();
    await note.waitFor({ state: 'detached' });
    await app.waitFor();
    await select.click();
    await note.waitFor();
    await pane.getByText('How to enable').focus();
    await page.keyboard.press('Enter');
    await pane.getByText(`installPreviewInspector({ parentOrigin: ${JSON.stringify(origin)} })`, { exact: true }).waitFor();
    // The note, steps open, never lies over the page: the app stays usable under it (preview-selection-bridge.md). It once sat on the
    // frame's top corner and took the click meant for the app's own button with CI's fonts (0.3.91), so this holds for any fonts.
    const [setup, view] = await Promise.all([pane.locator('.preview-inspect-setup').boundingBox(), page.locator('iframe.preview-frame').boundingBox()]);
    assert.ok(setup && view, 'the note and the page are both shown');
    const apart = setup.y + setup.height <= view.y + 1 || view.y + view.height <= setup.y + 1 || setup.x + setup.width <= view.x + 1 || view.x + view.width <= setup.x + 1;
    assert.ok(apart, `the setup note covers the page: note ${JSON.stringify(setup)}, page ${JSON.stringify(view)}`);
  };
  await showSetup();
  await button.click();
  assert.equal(await frame.locator('#save-count').innerText(), '1');
  {
    await capture('setup-wide');
    await page.setViewportSize({ width: 390, height: 844 });
    await openPhonePreview();
    await page.locator('.phone-preview').getByRole('button', { name: 'View', exact: true }).click();
    await app.waitFor();
    await showSetup();
    const card = pane.locator('.preview-inspect-setup');
    for (const width of [390, 360, 320]) {
      await page.setViewportSize({ width, height: 844 });
      await card.evaluate(el => { el.scrollTop = 0; });
      await page.waitForFunction(() => {
        const el = document.querySelector('.preview-inspect-setup');
        return el && el.scrollHeight > el.clientHeight && getComputedStyle(el).maskImage !== 'none';
      }, undefined, { timeout: 3000 });
      await capture(width === 390 ? 'setup-phone' : `setup-phone-${width}`);
      await card.evaluate(el => { el.scrollTop = el.scrollHeight; });
      await page.waitForFunction(() => {
        const el = document.querySelector('.preview-inspect-setup');
        return el && el.scrollTop + el.clientHeight >= el.scrollHeight - 1 && getComputedStyle(el).maskImage === 'none';
      }, undefined, { timeout: 3000 });
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await pane.getByRole('button', { name: 'View', exact: true }).click();
    await app.waitFor();
  }
  assert.deepEqual(errors, []);
  console.log('PASS: cross-origin Preview selection, exact review, Copy, navigation, keyboard, visibility and disposal.');

  if (agentId) {
    await page.evaluate(() => { location.hash = '#/preview'; });
    await page.waitForURL(/#\/preview$/);
    await address.fill('/');
    await address.press('Enter');
    await app.waitFor();
    await arm();
    await button.click();
    await instruction.fill('Use the short button label.\nKeep the existing layout.');
    const destination = pane.getByRole('combobox', { name: 'Destination agent' });
    await destination.waitFor();
    const send = pane.getByRole('button', { name: 'Send to agent' });
    assert.equal(await send.isDisabled(), true);
    const option = destination.locator('option').filter({ hasText: /fake.adapter/i }).first();
    await option.waitFor({ state: 'attached' });
    const value = await option.getAttribute('value');
    assert.ok(value);
    await destination.selectOption(value);
    const exactNote = await exact.inputValue();
    await send.click();
    const grant = page.getByRole('dialog', { name: /Allow sending messages to/ });
    await pressAnswer(grant.getByRole('button', { name: 'Allow for 1 hour' }));
    await grant.waitFor({ state: 'hidden' });
    await pane.getByText('Allow permission for this agent, then review and send the feedback again.').waitFor();
    await pane.getByRole('button', { name: 'Review another note' }).click();
    assert.equal(await send.isDisabled(), true);
    await destination.selectOption(value);
    assert.equal(await exact.inputValue(), exactNote);
    await send.click();
    const delivered = pane.getByText('Delivered to the agent.', { exact: true });
    const check = pane.getByRole('button', { name: 'Check delivery' });
    await delivered.or(check).waitFor();
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('.phone').filter({ has: pane }).waitFor();
    await delivered.or(check).waitFor();
    assert.equal(await instruction.inputValue(), 'Use the short button label.\nKeep the existing layout.');
    assert.equal(await exact.count(), 0);
    assert.equal(await destination.count(), 0);
    assert.equal(await send.count(), 0);
    for (let attempt = 0; attempt < 5 && !await delivered.isVisible(); attempt++) {
      await check.click({ timeout: 1000 }).catch(async (error) => {
        if (!await delivered.isVisible()) throw error;
      });
      await page.waitForTimeout(100);
    }
    await delivered.waitFor();
    const dismiss = pane.getByRole('button', { name: 'Dismiss' });
    assert.equal(await dismiss.evaluate((button) => {
      const bounds = button.getBoundingClientRect();
      return bounds.left >= 0 && bounds.right <= document.documentElement.clientWidth;
    }), true);
    await capture('receipt-phone');
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.locator('.phone').filter({ has: pane }).waitFor({ state: 'detached' });
    await delivered.waitFor();
    assert.equal(await instruction.inputValue(), 'Use the short button label.\nKeep the existing layout.');
    assert.equal(await exact.count(), 0);
    assert.equal(await destination.count(), 0);
    assert.equal(await send.count(), 0);
    await capture('receipt-wide');
    const project = page.getByRole('combobox').filter({ has: page.getByRole('option', { name: 'All projects' }) });
    await project.selectOption({ index: 1 });
    await delivered.waitFor({ state: 'hidden' });
    assert.equal(await instruction.count(), 0);
    await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agentId}`)}`);
    const sent = page.locator('[data-role=user]').filter({ hasText: 'Keep the existing layout.' });
    const reply = page.locator('[data-role=agent]').filter({ hasText: 'Keep the existing layout.' });
    await reply.waitFor();
    assert.equal(await sent.count(), 1);
    assert.equal(await reply.count(), 1);
    // The fake echoes the submitted note. Playwright's text normalization only changes runs of whitespace.
    const normalize = (value) => value.replace(/\s+/gu, ' ').trim();
    assert.ok(normalize(await reply.innerText()).includes(normalize(exactNote)));
    assert.deepEqual(errors, []);
    console.log('PASS: granting permission and explicitly sending the reviewed note delivers it once to the synthetic agent.');
  }
} catch (error) {
  if (stack) console.error((await stack.page.locator('body').innerText().catch(() => '')).slice(-2000));
  throw error;
} finally {
  await stack?.close();
  server.close();
}
