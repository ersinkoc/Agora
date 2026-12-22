// t-12803: the check of e2e-network.mjs itself, with its own small server and browser. A load whose network process is killed is named
// and done again; a broken page fails at once, also after such a death; a process that keeps dying ends the run. In WebKit, which says no
// such process, only the broken page is checked. A part that counts its failures and goes on follows the same rule, and the browser says
// at its close that its process died.
//   PW_DIR=<dir with node_modules/playwright-core> [E2E_ENGINE=webkit] node scripts/e2e-network-process.mjs
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { engine, launch } from './e2e-engine.mjs';
import { pageSilent, watchNetwork } from './e2e-network.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
// A script waits for `hold` when a case sets one, so the process dies with the request under way, never by a timer.
let hold;
let hangs = 0;
const server = createServer(async (q, r) => {
  if (q.url.endsWith('.js')) await hold?.();
  // A page whose own code never ends: it answers nothing, while this server and the network process do.
  if (q.url === '/hang.js') {
    r.setHeader('content-type', 'text/javascript');
    r.end(hangs-- > 0 ? 'for (;;);' : "document.body.dataset.ready = '1';");
    return;
  }
  if (q.url === '/app.js') {
    r.setHeader('content-type', 'text/javascript');
    r.end("document.body.dataset.ready = '1';");
    return;
  }
  r.setHeader('content-type', 'text/html');
  r.end(q.url === '/hang' ? '<body><script defer src="/hang.js"></script>' : q.url === '/broken' ? '<body><script src="/none.js"></script>' : '<body><script src="/app.js"></script>');
});
await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
const base = `http://127.0.0.1:${server.address().port}`;
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await launch(pw, { executablePath, args: ['--no-sandbox'] });
// Ends this browser's own network process.
const kill = async () => {
  const cdp = await browser.newBrowserCDPSession();
  const { processInfo } = await cdp.send('SystemInfo.getProcessInfo');
  const found = processInfo.find((p) => p.type === 'network.mojom.NetworkService');
  if (found) {
    process.kill(found.id, 'SIGKILL');
    // Until Chromium has noticed, it hands new requests to the dead process: a load right after would be cut too.
    for (let i = 0; i < 100; i++) {
      const { processInfo: now } = await cdp.send('SystemInfo.getProcessInfo');
      if (!now.some((p) => p.id === found.id)) break;
      await new Promise((ok) => setTimeout(ok, 20));
    }
  }
  await cdp.detach();
};
try {
  let page = await (await browser.newContext()).newPage();
  // One step that loads `path`: how often it ran, and whether it failed in the end.
  const load = async (net, path) => {
    let runs = 0;
    const failed = await net.step(path, async () => {
      runs++;
      await page.goto(base + path);
      await page.locator('body[data-ready]').waitFor({ state: 'attached', timeout: 3000 });
    }).then(() => false, () => true);
    return { runs, failed };
  };
  const net = watchNetwork(browser);
  await page.goto(`${base}/`);
  await net.mark();
  // A part that counts a failure (no `[data-ready]`) instead of throwing.
  let counted = 0;
  const part = async (path) => {
    let runs = 0;
    counted = 1; // one failure of an earlier part, which always stands
    await net.part(path, async () => {
      runs++;
      const own = await (await browser.newContext()).newPage();
      await own.goto(base + path).catch(() => {});
      if (!(await own.locator('body[data-ready]').waitFor({ state: 'attached', timeout: 3000 }).then(() => true, () => false))) counted++;
    }, { count: () => counted, reset: (n) => { counted = n; } });
    return { runs, counted };
  };
  assert.deepEqual(await part('/broken'), { runs: 1, counted: 2 });
  console.log('ok  a failure a part counts stands when no process died');
  assert.deepEqual(await load(net, '/'), { runs: 1, failed: false });
  assert.deepEqual(await load(net, '/broken'), { runs: 1, failed: true });
  assert.equal(await net.said(), '');
  console.log('ok  a broken page fails at once, and no process is blamed');
  // t-13114: a silent page is opened anew once in a run; one that stays silent, and a broken one that answers, still fail.
  const silentLoad = async (net, path) => {
    let runs = 0;
    const told = [];
    let own = await (await browser.newContext()).newPage();
    const failed = await net.step(path, async () => {
      runs++;
      await own.goto(base + path, { waitUntil: 'commit' });
      await own.locator('body[data-ready]').waitFor({ state: 'attached', timeout: 2000 });
    }, {
      silent: () => pageSilent(own, `${base}/`, 1500),
      again: async () => { void own.close().catch(() => {}); own = await (await browser.newContext()).newPage(); },
      failed: async (_, anew = false) => { told.push(anew); },
    }).then(() => false, () => true);
    return { runs, failed, told };
  };
  assert.deepEqual(await silentLoad(watchNetwork(browser), '/broken'), { runs: 1, failed: true, told: [false] });
  hangs = 1;
  const once = watchNetwork(browser);
  assert.deepEqual(await silentLoad(once, '/hang'), { runs: 2, failed: false, told: [true] });
  hangs = 1;
  assert.deepEqual(await silentLoad(once, '/hang'), { runs: 1, failed: true, told: [false] });
  hangs = 2;
  assert.deepEqual(await silentLoad(watchNetwork(browser), '/hang'), { runs: 2, failed: true, told: [true, false] });
  hangs = 0;
  console.log('ok  a page that answers nothing is opened anew once in a run; a broken page that answers is not');
  if (engine === 'chromium') {
    let left = 1;
    hold = async () => { if (left-- > 0) await kill(); };
    assert.deepEqual(await load(net, '/'), { runs: 2, failed: false });
    hold = undefined;
    assert.deepEqual(await load(net, '/broken'), { runs: 1, failed: true });
    assert.deepEqual(await load(net, '/broken'), { runs: 1, failed: true });
    console.log('ok  a load cut by a dead network process is done again, and a broken page after it still fails at once');
    await kill();
    assert.deepEqual(await load(net, '/'), { runs: 1, failed: false });
    assert.deepEqual(await load(net, '/'), { runs: 1, failed: false });
    assert.deepEqual(await load(net, '/broken'), { runs: 1, failed: true });
    console.log('ok  a death that did no harm excuses no failure two steps later');
    left = 1;
    hold = async () => { if (left-- > 0) await kill(); };
    assert.deepEqual(await load(net, '/broken'), { runs: 2, failed: true });
    console.log('ok  a broken page still fails when the process died too');
    left = 1;
    assert.deepEqual(await part('/'), { runs: 2, counted: 1 });
    left = 1;
    assert.deepEqual(await part('/broken'), { runs: 2, counted: 2 });
    console.log('ok  a part cut by a death is done again and drops only what the cut run counted; a broken page is still counted');
    hold = kill;
    const few = watchNetwork(browser, { max: 2 });
    await few.mark();
    page = await browser.newPage();
    assert.deepEqual(await load(few, '/'), { runs: 3, failed: true });
    assert.match(await few.said(), /^Chromium's network process died \(\d+, now (\d+|none)\)$/);
    console.log('ok  a process that keeps dying ends the run, and is named');
  }
  const said = [];
  const log = console.log;
  console.log = (line) => { said.push(line); log(line); };
  await browser.close();
  console.log = log;
  assert.equal(said.length, engine === 'chromium' ? 1 : 0);
} finally {
  await browser.close();
  server.close();
}
