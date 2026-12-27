// ADR-0114 D. A separate demo context keeps the fixture plugin and grant out of the signed-in window.
import { createHash } from 'node:crypto';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { chooseFrame } from './e2e-frame.mjs';

export async function checkPluginTerminalLink(browser, origin, engine, check) {
  const linkEntry = `
agora.onLink(function (text, id) {
  document.body.textContent = text;
  console.log('agora-e2e-link ' + JSON.stringify([text, id]));
  agora.open('main').then(function () { console.log('agora-e2e-link-open unexpected'); },
    function (err) { console.log('agora-e2e-link-open ' + err.message); });
});`;
  const linkCaps = ['pane.open', 'links.handle'];
  const declarations = [{ id: 'ticket', pattern: 'AB-[0-9]', panel: 'side', label: 'Ticket' }];
  const linkManifest = { version: '1.0.0', author: 'e2e', licence: 'MIT', min_agora: '0.1.0', entry: 'panel.js',
    panels: [{ id: 'main', kind: 'global' }, { id: 'side', kind: 'global' }], id: 'tickets', name: 'Tickets', links: declarations, capabilities: linkCaps, files: { 'panel.js': createHash('sha256').update(linkEntry).digest('hex') } };
  const linkPackage = JSON.stringify({ 'agora-plugin-bundle': 1, files: {
    'agora-plugin.json': Buffer.from(JSON.stringify(linkManifest)).toString('base64'),
    'panel.js': Buffer.from(linkEntry).toString('base64'),
  } });
  const linkStorage = {
    'agora.plugins.dev.v1': JSON.stringify([{ text: linkPackage }]),
    'agora.plugins.grants.v1': JSON.stringify({ tickets: {
      version: '1.0.0', seen: linkCaps, granted: linkCaps,
      links: JSON.stringify(declarations.map(({ id, pattern, panel, label }) => [id, pattern, panel, label])),
    } }),
    'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'terminal', bind: { agent: 'a2' } } }, focus: 'p1', touched: true }),
  };
  for (const scheme of ['dark', 'light']) {
    const linkCtx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 800 }, colorScheme: scheme, locale: 'en-US' });
    try {
      await linkCtx.addInitScript((kv) => {
        if (window !== window.top) return;
        localStorage.setItem('agora.attention.mode', 'off');
        for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, v);
      }, linkStorage);
      await chooseFrame(linkCtx);
      const linkPage = await linkCtx.newPage();
      const errors = [];
      linkPage.on('pageerror', (e) => errors.push(String(e)));
      const received = [];
      const actions = [];
      linkPage.on('console', (m) => {
        if (m.text().startsWith('agora-e2e-link ')) received.push(JSON.parse(m.text().slice('agora-e2e-link '.length)));
        if (m.text().startsWith('agora-e2e-link-open ')) actions.push(m.text().slice('agora-e2e-link-open '.length));
      });
      await linkPage.goto(`${origin}/#/demo`);
      const screen = linkPage.locator('.xterm-screen').first();
      await screen.waitFor();
      const decisions = linkPage.locator('#inspector-panel .approval-req[data-density="card"]');
      if (await decisions.first().isVisible()) {
        await linkPage.locator('#inspector-panel').getByRole('button', { name: 'Hide this panel' }).click();
        await decisions.first().waitFor({ state: 'hidden' });
      }
      await linkPage.locator('.terminal-host[data-cols][data-rows]').first().waitFor();
      await linkPage.locator('.xterm-helper-textarea').first().focus();
      const terminalText = 'AB-1 https://example.test/AB-2';
      await linkPage.keyboard.type(terminalText);
      await linkPage.waitForFunction((text) => document.querySelector('.xterm-rows')?.textContent?.includes(text), terminalText);
      const locate = () => screen.evaluate((el, text) => {
        const box = el.getBoundingClientRect();
        const host = el.closest('[data-cols][data-rows]');
        const rows = [...el.querySelectorAll('.xterm-rows > div')];
        const row = rows.findIndex((line) => line.textContent.includes(text));
        return {
          x: box.x, y: box.y, w: box.width / Number(host.dataset.cols), h: box.height / Number(host.dataset.rows),
          row, starts: rows[row]?.textContent.indexOf(text) ?? -1,
        };
      }, terminalText);
      // The terminal can resize between hovers. Use the row and cell dimensions drawn for this move.
      let fixture;
      const cell = async (offset) => {
        fixture = await locate();
        const { x, y, w, h, row, starts } = fixture;
        check(row >= 0 && starts >= 0, `the fixture terminal text is drawn (${scheme})`);
        return [x + (starts + offset + 0.5) * w, y + (row + 0.5) * h];
      };
      // The reachability walk keeps only the first line of the error and reports its own window.
      const waitFor = async (target, step) => {
        try {
          await target.waitFor({ timeout: 5000 });
        } catch (error) {
          const notices = await linkPage.locator('.terminal-float').allTextContents().catch(() => []);
          const context = JSON.stringify({ fixture, notices });
          throw new Error(`${engine} ${scheme} ${step} ${context}: ${error.message}`, { cause: error });
        }
      };
      await linkPage.mouse.move(...await cell(terminalText.length + 4)); // A blank cell of the same row.
      await linkPage.mouse.move(...await cell(0));
      const hint = linkPage.locator('.terminal-link', { hasText: 'Open in Tickets: Ticket' });
      await waitFor(hint, 'AB-1 plugin hint');
      check(received.length === 0, `hover sends no terminal data (${scheme})`);
      check(await linkPage.locator('.terminal-plugin-underline:not([hidden])').count() === 1, `the matching text has a dotted underline (${scheme})`);
      const shots = process.env.PLUGIN_LINK_SHOTS;
      if (shots) {
        mkdirSync(shots, { recursive: true });
        await linkPage.screenshot({ path: join(shots, `plugin-terminal-link-${engine}-${scheme}.png`) });
      }

      await linkPage.mouse.move(...await cell(terminalText.lastIndexOf('AB-2')));
      const webHint = linkPage.locator('.terminal-link', { hasText: 'https://example.test/AB-2' });
      await waitFor(webHint, 'AB-2 HTTP hint');
      check(await hint.count() === 0, `the HTTP link wins over the pattern on the same text (${scheme})`);
      const opened = linkPage.locator('iframe[data-plugin-frame="tickets"]');
      await linkPage.evaluate(() => {
        const card = document.createElement('div');
        card.id = 'e2e-link-decision';
        card.setAttribute('role', 'dialog');
        card.style.cssText = 'position:fixed;bottom:0;left:0;width:200px;height:40px';
        document.body.append(card);
      });
      const ticket = await cell(0);
      await linkPage.mouse.move(...ticket);
      await waitFor(hint, 'AB-1 plugin hint after leaving the HTTP link');
      await linkPage.mouse.click(...ticket);
      await waitFor(linkPage.getByText('Finish the open decision before opening this link.'), 'blocked click notice');
      check(await opened.count() === 0 && received.length === 0, `a visible decision keeps the plugin closed (${scheme})`);
      await linkPage.evaluate(() => document.getElementById('e2e-link-decision')?.remove());
      await linkPage.mouse.click(...await cell(0));
      await waitFor(opened, 'Tickets panel');
      for (const end = Date.now() + 5000; (!received.length || !actions.length) && Date.now() < end;) await linkPage.waitForTimeout(50);
      check(JSON.stringify(received) === '[["AB-1","ticket"]]', `one click delivers only the matched text and pattern id (${scheme})`);
      check(actions[0] === 'no-gesture' && await opened.getAttribute('inert') !== null, `the destination frame remains inert without an action turn (${scheme})`);
      check(await linkPage.locator('[data-pane]').count() === 2, `only the declared panel opened (${scheme})`);
      check(errors.length === 0, `no terminal link page errors (${scheme}): ${errors.join(' | ')}`);
    } finally { await linkCtx.close(); }
  }
}
