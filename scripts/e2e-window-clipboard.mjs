// A trusted copy gesture on a non-loopback HTTP origin, then a native paste.
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-window-clipboard.mjs
//   E2E_ENGINE=webkit WEBKIT=<path to WebKit> runs the same exercise in WebKit.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire, stripTypeScriptTypes } from 'node:module';
import { join } from 'node:path';
import { launchWebKit } from './webkit-home.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const source = readFileSync(new URL('../apps/web/src/net/clipboard.ts', import.meta.url), 'utf8');
const js = stripTypeScriptTypes(source);
const engine = process.env.E2E_ENGINE === 'webkit' ? 'webkit' : 'chromium';
const browser = await (engine === 'webkit'
  ? launchWebKit(pw)
  : pw.chromium.launch({ executablePath: process.env.CHROME, args: ['--no-sandbox'] }));

try {
  const text = 'Clipboard fixture — 𝄞\nsecond line';
  const html = `<!doctype html><meta charset="utf-8"><button id="copy">Copy</button><textarea id="paste"></textarea><output></output>
<script type="module">
import {writeClipboardText} from '/clipboard.mjs';
document.querySelector('#copy').onclick = async () => {
  const output = document.querySelector('output');
  try { await writeClipboardText(${JSON.stringify(text)}); output.textContent = 'copied'; }
  catch { output.textContent = 'failed'; }
};
</script>`;
  for (const scheme of ['http', 'https']) {
    const context = await browser.newContext();
    try {
      const page = await context.newPage();
      const origin = `${scheme}://clipboard.test`;
      // The two modules clipboard.ts imports (where a copy came from, the window's copy list) are not what this script checks: stubs.
      const modules = { '/clipboard.mjs': js, '/clipboardTarget': 'export const copiedFrom = () => undefined;', '/copyHistory': 'export const copyHistory = { record() {} };' };
      await page.route(`${origin}/**`, (route) => {
        const body = modules[new URL(route.request().url()).pathname];
        return body === undefined ? route.fulfill({ contentType: 'text/html', body: html }) : route.fulfill({ contentType: 'text/javascript', body });
      });
      await page.goto(`${origin}/`);
      assert.equal(await page.evaluate(() => isSecureContext), scheme === 'https');
      assert.equal(await page.evaluate(() => typeof navigator.clipboard?.writeText), scheme === 'https' ? 'function' : 'undefined');
      const copy = page.getByRole('button', { name: 'Copy' });
      await copy.click();
      await page.waitForFunction(() => document.querySelector('output')?.textContent === 'copied');
      if (engine === 'webkit' && process.platform === 'darwin') {
        console.log(`SKIP ${engine} ${scheme} Copy button focus: macOS WebKit does not focus a button on click`);
      } else {
        assert.equal(await copy.evaluate((el) => el === document.activeElement), true);
      }
      await page.locator('#paste').focus();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+v' : 'Control+v');
      await page.waitForFunction((expected) => document.querySelector('#paste')?.value === expected, text);
      console.log(`${engine} ${scheme}: copied and pasted the original text through the browser.`);
    } finally { await context.close(); }
  }
} finally {
  await browser.close();
}
