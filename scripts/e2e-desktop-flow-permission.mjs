// The packaged Flow permission page with fake local commands, at the desktop window's initial size.
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const browser = await launch(pw, { executablePath: process.env.CHROME });
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });

async function check(tag, colorScheme) {
  const page = await browser.newPage({ viewport: { width: 510, height: 500 }, colorScheme, locale: tag === 'tr' ? 'en-US' : 'tr-TR' });
  const locale = readFileSync(new URL('../locales/' + tag + '/desktop.ftl', import.meta.url), 'utf8');
  const text = Object.fromEntries([...locale.matchAll(/^desktop-flow-([\w-]+) = (.+)$/gm)].map(([, k, v]) => [k, v]));
  await page.route('http://desktop.test/**', route => {
    const path = new URL(route.request().url()).pathname;
    if (!/^\/(flow-policy\.(html|css|js)|shell\.css|fonts\/inter-latin(-ext)?\.woff2)$/.test(path)) return route.abort();
    const dir = path.startsWith('/fonts/') ? 'web/src/design' : 'desktop/ui';
    return route.fulfill({ path: fileURLToPath(new URL('../apps/' + dir + path, import.meta.url)) });
  });
  await page.addInitScript(({ tag, text }) => {
    window.saves = [];
    window.__TAURI__ = { core: { invoke: async (method, args) => {
      if (method === 'flow_settings_form') return { tag, text, machine: 'Build laptop', snapshot: { mode: 'give_and_check', revision: 'v1' } };
      if (method === 'save_flow_settings') {
        window.saves.push(args);
        if (window.saves.length === 1) throw 'failed';
        return { mode: args.mode, revision: 'v2' };
      }
      throw Error(method);
    } } };
  }, { tag, text });
  await page.goto('http://desktop.test/flow-policy.html');
  await page.locator('#flow-form').waitFor();
  await page.evaluate(() => document.fonts.ready);
  assert.equal(await page.locator('html').getAttribute('lang'), tag);
  for (const mode of ['off', 'give', 'give_and_check']) {
    const line = await page.locator('label').filter({ has: page.locator('input[value="' + mode + '"]') }).innerText();
    assert.ok(text[mode + '_help'] && line.includes(text[mode + '_help']), mode);
  }
  await page.locator('[value=off]').check();
  await page.locator('#save').click();
  const result = page.locator('#result');
  assert.ok((await result.innerText()).includes(text.give_and_check));
  assert.ok(await page.locator('[value=off]').isChecked());
  assert.ok(await page.locator('#save').isEnabled());
  const size = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.scrollHeight]);
  assert.deepEqual(size, [510, 500], tag + ' ' + colorScheme);
  if (shots) await page.screenshot({ path: join(shots, 'permission-' + tag + '-' + colorScheme + '.png') });
  await page.locator('#save').click();
  assert.equal(await result.innerText(), text.saved);
  assert.deepEqual(await page.evaluate(() => window.saves), Array(2).fill({ mode: 'off', revision: 'v1' }));
  await page.close();
}

try {
  for (const tag of ['tr', 'en']) for (const theme of ['dark', 'light']) await check(tag, theme);
} finally {
  await browser.close();
}
