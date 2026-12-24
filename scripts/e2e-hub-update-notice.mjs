// t-5959: run against the production web build and a disposable hub, node and fake adapter.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-hub-update-notice.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { nextBuild, root, startStack } from './browser-harness.mjs';

assert.ok(!process.env.AGORA_REMOTE_ORIGIN, 'The fixture needs its own disposable hub.');
const web = join(root, 'apps/web/dist');
const html = readFileSync(join(web, 'index.html'), 'utf8');
const entry = /\/assets\/index-[\w-]+\.js/.exec(html)?.[0];
assert.ok(entry, 'Build the production web app first.');
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });

for (const [theme, language, title, action] of [
  ['dark', 'en', 'Agora was updated. Reload to continue.', 'Reload'],
  ['light', 'tr', 'Agora güncellendi. Devam etmek için yeniden yükleyin.', 'Yeniden yükle'],
]) {
  const stack = await startStack();
  try {
    const { page, origin, start } = stack;
    // The next build, as a real update makes it: every chunk renamed (nextBuild).
    const updatedWeb = join(stack.work, 'updated-web');
    const { newer } = nextBuild(web, updatedWeb);

    await start('Fake chat agent');
    const composer = page.locator('form textarea');
    await composer.waitFor();
    await page.emulateMedia({ colorScheme: theme });
    const text = 'Unsent draft across the hub update';
    await composer.fill(text);
    const notice = page.locator('[data-updated-notice]');
    const head = page.waitForResponse(r => r.url() === origin + entry && r.request().method() === 'HEAD', { timeout: 30000 });
    await stack.stopHub();
    assert.equal(await notice.count(), 0, 'No update notice while disconnected');
    stack.startHub();
    assert.equal((await head).status(), 200);
    assert.equal(await notice.count(), 0, 'No update notice after a same-bundle restart');

    await page.evaluate((lang) => {
      localStorage.setItem('ui.language', lang);
      window.dispatchEvent(new StorageEvent('storage', { key: 'ui.language', newValue: lang }));
    }, language);
    // The language's messages are in before the hub goes: a language chosen while the hub is away, whose chunk the next build renames,
    // leaves the window in English (t-6517), which is not what this checks.
    await page.waitForFunction((lang) => document.documentElement.lang === lang, language, { timeout: 10000 });
    // start opens a standalone agent. Keep that draft check and watch the desktop alongside it.
    const desktop = await page.context().newPage();
    await desktop.goto(origin + '/#/projects');
    await desktop.locator('.shell-status').waitFor();
    await desktop.waitForFunction(lang => document.documentElement.lang === lang, language);
    const heights = () => desktop.locator('.shell-status, .shell-main').evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().height));
    const before = await heights();
    const missing = page.waitForResponse(r => r.url() === origin + entry && r.request().method() === 'HEAD', { timeout: 30000 });
    await stack.stopHub();
    stack.startHub(updatedWeb);
    assert.equal((await missing).status(), 404);
    await notice.waitFor({ timeout: 30000 });
    assert.equal(await page.locator('html').getAttribute('data-theme'), theme);
    assert.equal(await notice.count(), 1);
    assert.equal(await page.locator('.window-notices [data-updated-reload]').count(), 1);
    const status = desktop.locator('.shell-status [data-updated-notice]');
    await status.locator('[data-updated-reload]').waitFor({ timeout: 30000 });
    assert.equal(await status.getAttribute('aria-label'), title);
    assert.deepEqual(await heights(), before);
    await desktop.close();
    assert.ok((await notice.textContent()).includes(title));
    assert.equal(await notice.getAttribute('role'), 'status');
    assert.equal(await composer.inputValue(), text);
    if (shots) await page.screenshot({ path: join(shots, `hub-update-${theme}-${language}.png`), animations: 'disabled' });
    await Promise.all([page.waitForNavigation({ waitUntil: 'domcontentloaded' }), notice.getByRole('button', { name: action }).click()]);
    await page.waitForFunction(value => document.querySelector('form textarea')?.value === value, text, { timeout: 30000 });
    assert.equal(await notice.count(), 0, 'The new bundle has no stale notice');
    assert.ok(await page.locator(`script[type="module"][src="${newer}"]`).count(), 'Reload loaded the new bundle');
    assert.deepEqual(stack.errors, []);
    console.log(`PASS: ${theme} ${language}, same-bundle restart, update notice, and draft restored after Reload.`);
  } finally { await stack.close(); }
}
