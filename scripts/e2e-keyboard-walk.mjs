// By hand on a local scratch stack with the English UI. Only keyboard input after each page loads.
// Build apps/web and agora + agora-fake-agent first, then run node scripts/e2e-keyboard-walk.mjs.
import assert from 'node:assert/strict';
import { tabKey, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';

if (process.env.AGORA_REMOTE_ORIGIN) throw Error('This walk needs a disposable local stack');
const stack = await startStack({ meshRelay: true });
const p = stack.page;
const errors = [];
p.on('pageerror', e => errors.push(e.message));
const key = k => p.keyboard.press(k === 'Tab' ? tabKey() : k);
const active = s => p.evaluate(s => document.activeElement.matches(s), s);
const focused = s => p.waitForFunction(s => document.activeElement.matches(s), s, { timeout: 4000 });
const visible = s => p.locator(s).first().waitFor({ timeout: 8000 });
async function tabTo(selector, label = '') {
  for (let i = 0; i < 180; i++) {
    if (await p.evaluate(([s, label]) => {
      const e = document.activeElement;
      return e.matches(s) && (!label || e.textContent.trim() === label);
    }, [selector, label])) return;
    await key('Tab');
  }
  throw Error('Cannot reach ' + selector + ' ' + label + ' at ' + p.url());
}
async function hit(selector, label) {
  await tabTo(selector, label);
  await key('Enter');
}
async function page(width, hash = '#/') {
  await p.goto('about:blank');
  await p.setViewportSize({ width, height: width < 600 ? 844 : 900 });
  await p.goto(stack.origin + '/' + hash);
  await visible(width < 600 ? '[data-phone-tab=home]' : 'nav.shell-bar');
}
async function menu(label) {
  await visible('[role=menu]');
  for (let i = 0; i < 35; i++) {
    if (await p.evaluate(name => document.activeElement.dataset.label === name ||
      document.activeElement.innerText?.trim().startsWith(name), label)) return;
    await key('ArrowDown');
  }
  throw Error('Menu item missing ' + label);
}
async function desktop() {
  await page(1440);
  const more = '.shell-top__more button';
  await tabTo(more);
  await key('Tab');
  const next = await p.evaluateHandle(() => document.activeElement);
  await hit(more);
  await visible('[role=menu]');
  await key('ArrowDown');
  await key('Tab');
  await p.waitForFunction(e => document.activeElement === e, next, { timeout: 3000 });
  await next.dispose();
  await hit(more);
  await menu('Layout');
  await key('Enter');
  await menu('Save layout as…');
  await key('Enter');
  await visible('[role=dialog] input');
  await key('Tab');
  await key('Escape');
  await focused(more + ':focus-visible');
  console.log('ok   menu Tab, submenu and Save layout as');
  await key('Control+k');
  await visible('.palette');
  await key('ArrowDown');
  await key('Escape');
  await p.locator('.palette').waitFor({ state: 'hidden' });
  await hit('nav.shell-bar button[title=Settings]');
  await visible('.shell-settings__group');
  for (const section of ['Notifications', 'Terminal', 'Keyboard', 'Sign-in and lock', 'Devices and trust', 'Agents',
    'Helpers', 'Shared with agents', 'Plugins', 'Activity log', 'About and updates', 'Advanced', 'Appearance']) {
    await hit('.shell-settings__group button', section);
    await p.waitForFunction(label => [...document.querySelectorAll('.shell-settings__group button[aria-current]')]
      .some(e => e.textContent.trim() === label), section, { timeout: 4000 });
    if (section === 'Keyboard') {
      const button = '[data-settings-section] button';
      await hit(button, 'Import…');
      await visible('[role=dialog]');
      await key('Tab');
      await key('Escape');
      await focused(button);
      assert.equal(await p.evaluate(() => document.activeElement.textContent.trim()), 'Import…');
    }
  }
  console.log('ok   palette, settings and Import');
  await page(1440, '#/agents');
  const agents = '.shell-place[title="Agents"]';
  await visible(agents + '[aria-current=page][aria-expanded]');
  await tabTo(agents);
  const expanded = await p.locator(agents).getAttribute('aria-expanded');
  await key('Control+b');
  await visible(agents + '[aria-expanded="' + (expanded === 'true' ? 'false' : 'true') + '"]');
  await key('Control+b');
  await visible(agents + '[aria-expanded="' + expanded + '"]');
  const rails = ['needs', 'changes', 'board', 'messages', 'clipboard', 'usage'];
  // Selecting the current rail toggles it. Change away before testing each shortcut.
  for (const number of [2, 1, 2, 3, 4, 5, 6]) {
    const selector = '#rail-' + rails[number - 1] + '[aria-selected=true]';
    if (number === 2 && await p.locator(selector).isVisible()) continue;
    await key('Alt+Shift+' + number);
    await visible(selector);
  }
  console.log('ok   sidebar and all six shortcuts');
  await page(1440, '#/agents');
  const options = 'button[aria-label^="Pane options:"]';
  await hit(options);
  await menu('Split right');
  await key('Enter');
  await visible('button[aria-label="Close pane"]');
  await hit('button[aria-label="Close pane"]');
  await p.waitForFunction(() => document.activeElement.closest('[data-pane]'), null, { timeout: 4000 });
  console.log('ok   split and close pane');
}
async function phone() {
  await page(390);
  // Playwright's Windows WebKit skips native links with both Tab and Alt+Tab.
  // Keep the link walk on macOS WebKit and every other browser.
  if (process.platform === 'win32' && process.env.E2E_ENGINE === 'webkit') {
    console.log('SKIP phone navigation and Changes focus: Windows WebKit skips native links in its Tab order');
    return;
  }
  for (const name of ['projects', 'chat', 'machines', 'home', 'agents', 'machines', 'projects', 'home']) {
    const selector = '[data-phone-tab=' + name + ']';
    await hit(selector);
    await focused(selector + '[aria-current=page]:focus-visible');
    if (name === 'projects') {
      await tabTo('a[data-tab=changes]');
      await p.waitForFunction(() => {
        const r = document.activeElement.getBoundingClientRect();
        return r.left >= 24 && r.right <= innerWidth - 24;
      }, null, { timeout: 3000 });
    }
  }
  console.log('ok   phone navigation and Changes focus');
}
async function board() {
  const title = '[data-task-select]';
  const details = '[data-task-id] button[aria-label^="Details for"]';
  const dialog = '[data-board-task-dialog]';
  async function tabInside() {
    await key('Tab');
    // WebKit can stop on the scrollable dialog itself. Focus must stay
    // inside it, and the next Tab must reach a descendant.
    await p.waitForFunction(s => document.activeElement?.closest(s) != null, dialog, { timeout: 4000 });
    if (await active(dialog)) await key('Tab');
    await focused(dialog + ' :focus');
  }
  await page(1440);
  await hit('nav.shell-bar button[title=Projects]');
  await visible('[data-project-view=columns]');
  await hit('[data-project-view=columns]');
  await visible(title);
  // The title opens the details itself; the card's other buttons are reached by Tab.
  await tabTo('[data-task-id] button:not([data-task-select])');
  await hit(title);
  await focused(dialog + ' button[aria-label=Close]');
  await tabInside();
  await key('Escape');
  await focused(title);
  console.log('ok   Details button returns');
  await tabTo(title);
  await key('Shift+F10');
  await menu('Details');
  await key('Enter');
  await focused(dialog + ' button[aria-label=Close]');
  await tabInside();
  await key('Escape');
  await focused(title);
  console.log('ok   Details from the card menu returns to its title');
  await page(1440, '#/machines/map');
  await tabTo('[data-machines-tab=map] [data-office-views] [aria-checked=true]');
  await key('End');
  await visible('.fleet-map');
  if (!await p.locator('[data-map-project]').count()) {
    await tabTo('[aria-label="Group by"] [aria-checked=true]');
    await key('ArrowRight');
  }
  await visible('[data-map-project]');
  await hit('[data-map-project]');
  await visible('[role=dialog]');
  // The project's part of the window arrives a moment after the dialog's head.
  await visible('[role=dialog] [data-project-tab]');
  if (!await p.locator(title).count()) {
    await tabTo('[data-project-tab][aria-selected=true]');
    for (let i = 0; i < 10 && !await active('[data-project-tab=tasks]'); i++) await key('ArrowRight');
  }
  await visible(details);
  await hit(details);
  await focused(dialog + ' button[aria-label=Close]');
  await tabInside();
  assert.equal(await p.locator('[role=dialog]').count(), 2);
  await key('Escape');
  await focused(details);
  await key('Escape');
  await focused('[data-map-project]');
  console.log('ok   nested task, board and map');
}
try {
  const agent = stack.run(['agent', 'start', 'fake-adapter', '--cwd', stack.proj]).match(/agent-\d+/)?.[0];
  assert.ok(agent);
  const client = await meshRelay(stack.bin, stack.home, agent, 'keyboard-walk');
  try {
    const task = await client.tool('task_create', { title: 'Keyboard walk' });
    assert.ok(!task.error && !task.rpcError);
  } finally { client.close(); }
  for (const colorScheme of ['light', 'dark']) {
    await p.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
    console.log(colorScheme);
    try {
      await board();
      await desktop();
      await phone();
      assert.deepEqual(errors, []);
    } catch (cause) {
      throw new Error(`Keyboard walk failed in ${colorScheme} at ${p.viewportSize()?.width}px on ${p.url()}`, { cause });
    }
  }
} finally { await stack.close(); }
