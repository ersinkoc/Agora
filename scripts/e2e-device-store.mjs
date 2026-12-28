// t-12413: exercise the browser's real key store on a fresh origin, without opening the rest of the window.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { engine, launch } from './e2e-engine.mjs';
import { serveBuild } from './vite-server.mjs';

const pw = createRequire(join(process.env.PW_DIR, 'x.js'))('playwright-core');
const server = await serveBuild({
  name: 'store-test',
  source: "import { indexedDbStore, newDevice, thisDevice } from '/src/net/approval.ts'; window.storeTest = { indexedDbStore, newDevice, thisDevice };",
});
let browser;
try {
  browser = await launch(pw, { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
  const context = await browser.newContext();
  const url = `http://127.0.0.1:${server.port}/__store-test.html`;
  // Keep references alive in both pages so collection cannot hide an open connection.
  await context.addInitScript(() => {
    const connections = [];
    const open = indexedDB.open.bind(indexedDB);
    indexedDB.open = (...args) => {
      const request = open(...args);
      request.addEventListener('success', () => connections.push(request.result));
      return request;
    };
  });
  const first = await context.newPage();
  await first.goto(url);
  const saved = await first.evaluate(async () => {
    const { indexedDbStore, newDevice } = window.storeTest;
    const { id, publicKeyHex } = await newDevice(indexedDbStore());
    return { id, publicKeyHex };
  });
  const next = await context.newPage();
  await next.goto(url);
  for (const page of [first, next]) {
    const loaded = await page.evaluate(async () => {
      const { indexedDbStore, thisDevice } = window.storeTest;
      const { id, publicKeyHex } = await thisDevice(indexedDbStore());
      return { id, publicKeyHex };
    });
    assert.deepEqual(loaded, saved, 'the saved device persists across pages');
  }
  const result = await next.evaluate(() => new Promise((resolve, reject) => {
    const request = indexedDB.open('agora-device', 2);
    // A connection closed a moment ago may still end its last transaction: the browser says `blocked` and upgrades right after (seen in
    // WebKit on a busy machine). One that was left open never lets the upgrade through.
    request.onblocked = () => setTimeout(() => resolve('blocked'), 5000);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => { request.result.close(); resolve('upgraded'); };
  }));
  assert.equal(result, 'upgraded', 'an earlier save or load blocked the version change');
  console.log(`ok   ${engine}: same device on two loads, version change unblocked`);
} finally {
  await browser?.close();
  await server.close();
}
