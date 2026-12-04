// The development SDK on two disposable HTTP origins. Only the synthetic page handles app gestures.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const sdk = new Map(['inspector.mjs', 'element.mjs', 'protocol.mjs'].map((name) =>
  [`/${name}`, readFileSync(new URL(`../packages/preview-inspector/${name}`, import.meta.url))]));
const address = (server) => `http://127.0.0.1:${server.address().port}`;
const html = (response, body) => {
  response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
  response.end(body);
};
const app = createServer((request, response) => {
  if (sdk.has(request.url)) {
    response.writeHead(200, { 'content-type': 'text/javascript' });
    response.end(sdk.get(request.url));
    return;
  }
  html(response, `<!doctype html><meta charset="utf-8"><title>Synthetic Preview app</title>
    <main id="box" style="padding: 20px">Visible wrapper
      <details>
        <div>CLOSED_DETAILS_SENTINEL</div>
        <summary>Visible summary</summary>
        <p>ANOTHER_HIDDEN_DETAIL</p>
        <summary>HIDDEN_SECOND_SUMMARY</summary>
      </details>
      <details open><summary>Open summary</summary><p>Visible detail</p></details>
    </main>
    <button id="action">Save widget</button>
    <script type="module">
      import { installPreviewInspector } from '/inspector.mjs';
      installPreviewInspector({ parentOrigin: ${JSON.stringify(address(parent))} });
      window.interactions = { pointerdown: 0, mousedown: 0, pointerup: 0, mouseup: 0, touchstart: 0, touchend: 0, click: 0, keydown: 0, keyup: 0 };
      const action = document.querySelector('#action');
      for (const type of Object.keys(interactions)) action.addEventListener(type, () => {
        interactions[type]++;
        if (type === 'pointerdown' || type === 'touchstart') history.pushState(null, '', '/' + type + '-activated');
      });
      document.body.dataset.ready = 'true';
    </script>`);
});
const parent = createServer((_request, response) => {
  html(response, `<!doctype html><meta charset="utf-8"><title>Preview selection fixture</title><iframe
    src="${address(app)}/" style="width: 600px; height: 480px"></iframe>`);
});
const listen = (server) => new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
await Promise.all([listen(app), listen(parent)]);
let browser;
try {
  const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
  browser = await pw.chromium.launch({ executablePath, args: ['--no-sandbox'] });
  const page = await browser.newPage({ hasTouch: true });
  const frame = page.frameLocator('iframe');
  const action = frame.locator('#action');
  const arm = async () => {
    await page.goto(address(parent));
    await frame.locator('[data-ready=true]').waitFor();
    await page.evaluate((origin) => {
      const source = document.querySelector('iframe').contentWindow;
      const identity = { bridge: 'preview-inspect', version: 1, generation: 1, session: 'a'.repeat(32) };
      window.received = [];
      window.addEventListener('message', function ready(event) {
        if (event.origin !== origin || event.source !== source || event.data.type !== 'ready') return;
        window.removeEventListener('message', ready);
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = (reply) => window.received.push(reply.data);
        source.postMessage({ ...identity, type: 'connect', document: event.data.document }, origin, [port2]);
      });
      source.postMessage({ ...identity, type: 'hello' }, origin);
    }, address(app));
    await page.waitForFunction(() => window.received?.some((message) => message.type === 'armed'));
  };
  const result = () => page.waitForFunction(() => window.received?.find((message) =>
    message.type === 'selected' || message.type === 'ended')).then((handle) => handle.jsonValue());
  const failures = [];
  const check = async (label, run) => {
    try { await run(); console.log(`PASS: ${label}`); }
    catch (error) { failures.push(`${label}: ${error.message}`); }
  };

  await check('closed details expose only their rendered summary', async () => {
    await arm();
    await frame.locator('#box').click({ position: { x: 4, y: 4 } });
    const selection = await result();
    assert.equal(selection.type, 'selected');
    assert.match(selection.element.text, /Visible wrapper.*Visible summary.*Open summary.*Visible detail/s);
    assert.doesNotMatch(selection.element.text, /CLOSED_DETAILS_SENTINEL|ANOTHER_HIDDEN_DETAIL|HIDDEN_SECOND_SUMMARY/);
  });
  await check('selection owns down, up and click before the app can navigate', async () => {
    await arm();
    await action.click();
    const selection = await result();
    assert.equal(selection.type, 'selected', JSON.stringify(selection));
    const counts = await action.evaluate(() => window.interactions);
    assert.ok(Object.values(counts).every((count) => count === 0), JSON.stringify(counts));
    await action.click();
    const ordinary = await action.evaluate(() => ({ counts: window.interactions, path: location.pathname }));
    assert.equal(ordinary.counts.pointerdown, 1);
    assert.equal(ordinary.counts.click, 1);
    assert.equal(ordinary.path, '/pointerdown-activated');
  });
  await check('a touch selects without activating the app on touchstart or touchend', async () => {
    await arm();
    await action.tap();
    assert.equal((await result()).type, 'selected');
    const counts = await action.evaluate(() => window.interactions);
    assert.ok(Object.values(counts).every((count) => count === 0), JSON.stringify(counts));
    await action.tap();
    const ordinary = await action.evaluate(() => ({ counts: window.interactions, path: location.pathname }));
    assert.equal(ordinary.counts.touchstart, 1);
    assert.equal(ordinary.path, '/touchstart-activated');
  });
  for (const key of ['Enter', 'Space']) await check(`${key} guards both key events and native activation`, async () => {
    await arm();
    await action.focus();
    await page.keyboard.press(key);
    assert.equal((await result()).type, 'selected');
    const counts = await action.evaluate(() => window.interactions);
    assert.equal(counts.keydown, 0);
    assert.equal(counts.keyup, 0);
    assert.equal(counts.click, 0);
  });
  assert.deepEqual(failures, []);
} finally {
  await browser?.close();
  app.close();
  parent.close();
}
