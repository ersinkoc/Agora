// t-14152. Render the real machine dialogs on fixtures, without a hub or any machine actions.
// After npm ci and npm run gen in apps/web, set PW_DIR and CHROME as for screenshots-machine-rename.mjs.
// Optionally set E2E_SHOTS to a directory for the pictures.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web/', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const out = process.env.E2E_SHOTS;
if (out) mkdirSync(out, { recursive: true });

const fixture = `
import { createRoot } from 'react-dom/client';
import './design/app.css';
import './phone/phone.css';
import { initTheme } from './themes/store';
import { loadLanguage, setLanguage } from './i18n';
import { ForgetMachines } from './components/ForgetMachines';
import { RenameMachine } from './components/RenameMachine';
import { RestartMachine } from './components/RestartMachine';

initTheme();
const root = createRoot(document.getElementById('root'));
const machines = Array.from({ length: 10 }, (_, i) => ({
  id: 'linux-' + i, name: 'istanbul-customer-services-integration-runner-' + i,
  os: 'linux', online: false, lastSeenMs: 1, agentsRunning: 0,
}));
const noop = () => {};
const lang = location.search.slice(1);
loadLanguage(lang).then(() => {
  setLanguage(lang);
  window.showMachineDialog = mode => root.render(
    mode === 'rename' ? <RenameMachine m={{ ...machines[0], displayName: machines[0].name, hostname: machines[1].name }} onRename={noop} onClose={noop} />
    : mode === 'restart' ? <RestartMachine machine={{ ...machines[0], online: true }} onRestart={noop} onClose={noop} />
    : <ForgetMachines key={mode} machines={mode === 'one' ? machines.slice(0, 1) : machines}
        now={1700000000000} cleanup={mode === 'many'} onForget={noop} onClose={noop} />
  );
});
`;

const server = await createServer({
  root: web, logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null },
  plugins: [{ name: 'machine-dialog-fixture', enforce: 'pre', transform(_code, id) {
    if (id.endsWith('/src/main.tsx')) return fixture;
  } }],
});
await server.listen();
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const lang of ['tr', 'en']) for (const colorScheme of ['light', 'dark']) for (const font of [16, 32]) {
    const page = await browser.newPage({ locale: lang, colorScheme, reducedMotion: 'reduce', hasTouch: true });
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Page.setFontSizes', { fontSizes: { standard: font } });
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/?${lang}`);
    await page.waitForFunction(() => !!window.showMachineDialog);
    assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).fontSize), font + 'px');
    for (const width of [320, 390, 1280]) {
      await page.setViewportSize({ width, height: 844 });
      for (const mode of ['many', 'one', 'rename', 'restart']) {
        const key = [mode, width, lang, colorScheme, ...(font === 32 ? ['large'] : [])].join('-');
        await page.evaluate(m => window.showMachineDialog(m), mode);
        const dialog = page.locator('.kit-dialog');
        await dialog.locator(({ many: 'li:nth-child(10)', one: 'li:only-child', rename: '[data-rename-input]', restart: '[data-restart-agents]' })[mode]).waitFor();
        await page.evaluate(() => document.fonts.ready);
        if (out) await page.screenshot({ path: join(out, key + '.png'), animations: 'disabled' });
        const issues = await dialog.evaluate((box, { mode, font }) => {
          const problems = [];
          const bounds = box.getBoundingClientRect();
          if (box.scrollWidth > box.clientWidth + 1) problems.push('horizontal scroll');
          for (const el of box.querySelectorAll('button, input, strong, code, h2')) {
            const rect = el.getBoundingClientRect();
            if (font === 16 && el.matches('button') && rect.height < 44) problems.push('small touch target: ' + el.textContent);
            if (rect.left < bounds.left - 1 || rect.right > bounds.right + 1 || !rect.width
                || (!el.matches('input') && el.scrollWidth > el.clientWidth + 1)) problems.push(el.outerHTML.slice(0, 100));
          }
          if (mode === 'one' || mode === 'many') {
            if (!box.querySelector('[data-keep]:focus')) problems.push('Keep lost initial focus');
            const list = box.querySelector('ul');
            if (mode === 'many') {
              if (font === 16 && list.scrollHeight <= list.clientHeight) problems.push('long list does not scroll');
              if (font === 32 && (list.scrollHeight > list.clientHeight + 1 || box.scrollHeight <= box.clientHeight)) {
                problems.push('large text needs one scroll for the whole dialog');
              }
            }
            const check = box.querySelector('.forget-row--check').getBoundingClientRect();
            if (list.getBoundingClientRect().bottom > check.top + 1) problems.push('list overlaps refusal');
            for (const button of box.querySelectorAll('button')) {
              const rect = button.getBoundingClientRect();
              if (rect.top < check.bottom - 1 || (box.scrollHeight <= box.clientHeight && rect.bottom > bounds.bottom + 1)) problems.push('button outside footer');
            }
          }
          // A tall dialog can scroll as well as its list. Test each target after scrolling
          // both containers, since an overlapping row can leave the checkbox in the DOM.
          for (const el of box.querySelectorAll('input, button:not(:disabled)')) {
            el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
            const r = el.getBoundingClientRect();
            const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
            if (!el.contains(top)) problems.push('covered: ' + el.outerHTML.slice(0, 100));
          }
          return problems;
        }, { mode, font });
        assert.deepEqual(issues, [], key + ' ' + issues.join(', '));
        console.log('ok', key);
      }
    }
    await page.close();
  }
} finally {
  await browser?.close();
  await server.close();
}
