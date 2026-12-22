// t-12641. Run with the prerequisites of browser-harness.mjs, locally first.
// node scripts/perf-preview-echo.mjs [0|100|20|5|2|long|browser]. Long uses 100 Mbit/s at 80 ms.
// Browser puts the 5 Mbit/s relay on the browser side only, across all of its connections.
// Chromium and the scratch node run together. Two pages share a device and the node's uplink.
// The Python stand-in echoes a numbered marker so unrelated redraws cannot finish a sample.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { Worker } from 'node:worker_threads';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { request } from 'node:https';
import { once } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';
import { startStack } from './browser-harness.mjs';

const program = String.raw`
import os, tty
tty.setraw(0)
os.write(1, b'ready\r\n')
n = 0
while True:
    c = os.read(0, 1)
    if not c: break
    if c == b'x':
        n += 1
        os.write(1, ('\recho-%06d!' % n).encode())
`;
const files = 240;
const fileBytes = 64 * 1024;
const downloadBytes = 32 * 1024 * 1024;
const payload = Buffer.alloc(downloadBytes, 65);
const server = createServer((req, res) => {
  const path = new URL(req.url, 'http://localhost').pathname;
  res.setHeader('Cache-Control', 'no-store');
  if (path === '/asset' || path === '/large') {
    res.setHeader('Content-Type', 'application/octet-stream');
    res.end(path === '/asset' ? payload.subarray(0, fileBytes) : payload);
    return;
  }
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end('<!doctype html><title>Fixture</title><p id="ready">Ready</p>');
});

function stats(values) {
  assert(values.length, 'no samples during load');
  const xs = [...values].sort((a, b) => a - b);
  const at = p => xs[Math.ceil(xs.length * p) - 1];
  const median = (xs[Math.floor((xs.length - 1) / 2)] + xs[Math.floor(xs.length / 2)]) / 2;
  return { n: xs.length, p50: median, p95: at(.95), p99: at(.99), worst: xs.at(-1) };
}

// RTT proxy through the same link model, without preview traffic. Time the HEAD request
// from TLS readiness to response headers, excluding TCP and TLS connection establishment.
async function baseline(port, hubDir) {
  const ca = readFileSync(join(hubDir, 'ca.pem'));
  const times = [];
  for (let i = 0; i < 30; i++) {
    const req = request({ host: 'localhost', family: 4, port, agent: false, ca, method: 'HEAD', path: '/' });
    req.setTimeout(5000, () => req.destroy(new Error('baseline timed out')));
    let start;
    req.once('socket', socket => socket.once('secureConnect', () => {
      start = performance.now();
      req.end();
    }));
    const [res] = await once(req, 'response');
    times.push(performance.now() - start);
    res.resume();
    await once(res, 'end');
  }
  return stats(times);
}

async function openPreview(page, origin, port) {
  const preview = await page.context().newPage();
  await preview.addInitScript(() => {
    if (window === window.top) localStorage.setItem('agora.workspace.v1', JSON.stringify({
      version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'preview' } }, focus: 'p1', touched: true,
    }));
  });
  await preview.goto(origin + '/#/');
  const pane = preview.locator('[data-layout-root]');
  await pane.getByText('Open a port manually', { exact: true }).click();
  const form = pane.getByRole('form', { name: 'Open a port manually' });
  await form.getByRole('textbox', { name: 'Port' }).fill(String(port));
  await form.getByRole('button', { name: 'Open', exact: true }).click();
  await pane.frameLocator('iframe').locator('#ready').waitFor();
  const frame = await (await pane.locator('iframe').elementHandle()).contentFrame();
  assert.notEqual(new URL(frame.url()).port, String(port));
  await page.bringToFront();
  return frame;
}

// Run inside the preview's origin. Measure from navigation through the last body.
// The many-file fixture loads six independent resources at a time, like a page fetching modules.
async function load(frame, phase, round) {
  const url = new URL(frame.url());
  url.searchParams.set('run', phase + round);
  await frame.goto(url.href, { waitUntil: 'domcontentloaded' });
  return frame.evaluate(async ({ phase, round, files, fileBytes, downloadBytes }) => {
    const many = phase === 'page';
    const count = many ? files : 1;
    let next = 0;
    async function worker() {
      while (next < count) {
        const path = many ? 'asset' : 'large';
        const response = await fetch('/' + path + '?id=' + next++ + '&round=' + round);
        if (!response.ok || (await response.arrayBuffer()).byteLength !== (many ? fileBytes : downloadBytes)) {
          throw new Error('incomplete preview response');
        }
      }
    }
    await Promise.all(Array.from({ length: many ? 6 : 1 }, worker));
    const ms = performance.now();
    return { start: performance.timeOrigin, ms, count, bytes: many ? files * fileBytes : downloadBytes };
  }, { phase, round, files, fileBytes, downloadBytes });
}

async function terminal(page) {
  await page.locator('.xterm-rows').getByText('ready', { exact: false }).first().waitFor();
  await page.focus('.xterm-helper-textarea');
  // Both ends of the interval use the terminal document's clock. Playwright's own round trip is excluded.
  await page.evaluate(() => {
    const rows = document.querySelector('.xterm-rows');
    let seq = 0;
    // Like perf-panes, listen on the page's actual socket. Match the marker rather than
    // the first frame back, which could be a command acknowledgement or unrelated update.
    let marker;
    let arrived;
    const watched = new WeakSet();
    const decoder = new TextDecoder();
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (!watched.has(this)) {
        watched.add(this);
        this.addEventListener('message', e => {
          if (marker && !arrived && e.data instanceof ArrayBuffer && e.data.byteLength < 256
              && decoder.decode(e.data).includes(marker)) arrived = e.timeStamp;
        });
      }
      return send.call(this, data);
    };
    document.addEventListener('keydown', e => {
      if (e.key !== 'x') return;
      const t = performance.now();
      marker = 'echo-' + String(++seq).padStart(6, '0') + '!';
      arrived = undefined;
      window.echoSample = new Promise(resolve => {
        const observer = new MutationObserver(() => {
          if (!rows.textContent.includes(marker)) return;
          observer.disconnect();
          clearTimeout(timer);
          requestAnimationFrame(() => resolve({
            at: performance.timeOrigin + t, ms: performance.now() - t,
            frame: arrived === undefined ? null : arrived - t,
          }));
        });
        observer.observe(rows, { subtree: true, childList: true, characterData: true });
        const timer = setTimeout(() => { observer.disconnect(); resolve(null); }, 5000);
      });
    }, true);
  });
  return async () => {
    await page.keyboard.press('x');
    const sample = await page.evaluate(() => {
      const current = window.echoSample;
      delete window.echoSample;
      return current;
    });
    assert(sample, 'missing numbered terminal echo');
    await sleep(15);
    return sample;
  };
}

assert(!process.env.AGORA_REMOTE_ORIGIN, 'use only a local scratch hub');
const browserLink = process.argv[2] === 'browser';
const long = process.argv[2] === 'long';
const mbps = browserLink ? 5 : long ? 100 : Number(process.argv[2] ?? 0);
const rtt = long ? 80 : new Map([[2, 60], [0, 0], [100, 2], [20, 20], [5, 40]]).get(mbps);
assert(rtt !== undefined, 'expected 0, 100, 20, 5, 2, long or browser');
const capacity = 256 * 1024;
let worker;
let nodePort;
async function nodeRelay(port, previewPort) {
  worker = new Worker(new URL(browserLink ? './preview-browser-link.mjs' : './perf-preview-link.mjs', import.meta.url), {
    workerData: { port, previewPort, mbps, rtt, capacity },
  });
  [nodePort] = await once(worker, 'message');
  return nodePort;
}

let stack;
try {
  console.log(JSON.stringify({ mbps: mbps || 'direct', rtt, queueBytes: mbps ? capacity : 0 }));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  stack = await startStack({ shellLaunch: ['python3', '-c', program], browserRelay: browserLink ? nodeRelay : undefined, nodeRelay: mbps && !browserLink ? nodeRelay : undefined });
  const { page, origin } = stack;
  const frame = await openPreview(page, origin, server.address().port);
  await stack.start('Shell');
  const key = await terminal(page);
  for (let i = 0; i < 5; i++) await key();
  if (browserLink) { worker.postMessage(true); await once(worker, 'message'); }
  const phases = browserLink ? ['before', 'page']
    : mbps === 2 ? ['before', 'page', 'resume']
      : ['before', 'page', 'after', 'download', ...(mbps === 5 ? ['pause'] : [])];
  const rounds = browserLink || mbps === 2 ? 1 : 3;
  const summary = new Map();
  for (let round = 1; round <= rounds; round++) {
    console.log(JSON.stringify({ round, headMs: await baseline(browserLink ? nodePort[0] : nodePort ?? stack.port, stack.hubDir) }));
    for (const phase of phases) {
      const samples = [];
      let traffic;
      if (phase === 'resume') {
        await sleep(2500);
        let done = false;
        const resume = (async () => { await sleep(3500); while (!done) samples.push(await key()); })();
        [traffic] = await Promise.all([load(frame, 'page', round + 3).finally(() => { done = true; }), resume]);
        console.log(JSON.stringify({ first: samples[0], last: stats(samples.slice(-50).map(s => s.ms)) }));
      } else if (phase === 'pause') {
        await sleep(2500);
        const first = (async () => { await sleep(3500); samples.push(await key()); })();
        [traffic] = await Promise.all([load(frame, 'page', round + 3), first]);
      } else if (phase === 'page' || phase === 'download') {
        let done = false;
        const typing = (async () => { while (!done) samples.push(await key()); })();
        [traffic] = await Promise.all([load(frame, phase, round).finally(() => { done = true; }), typing]);
      } else {
        for (let i = 0; i < 40; i++) samples.push(await key());
      }
      // Include keys pressed during the transfer even when their echo arrived later.
      const during = samples.filter(s => !traffic || (s.at >= traffic.start && s.at < traffic.start + traffic.ms));
      const frames = during.map(s => s.frame).filter(Number.isFinite);
      if (!summary.has(phase)) summary.set(phase, { samples: [], loads: [] });
      const group = summary.get(phase);
      group.samples.push(...during);
      if (traffic) group.loads.push(traffic.ms);
      console.log(JSON.stringify({ round, phase, displayMs: stats(during.map(s => s.ms)), frameMs: frames.length ? stats(frames) : null,
        loadMs: traffic?.ms, bytes: traffic?.bytes, files: traffic?.count }));
    }
  }
  for (const [phase, { samples, loads }] of summary) {
    const frames = samples.map(s => s.frame).filter(Number.isFinite);
    console.log(JSON.stringify({ phase, rounds, displayMs: stats(samples.map(s => s.ms)),
      frameMs: frames.length ? stats(frames) : null, loadMs: loads.length ? stats(loads) : undefined }));
  }
  if (browserLink) {
    worker.postMessage(true);
    const [transferred] = await once(worker, 'message');
    assert(transferred.main > 0 && transferred.preview >= files * fileBytes, 'both browser ports use the relay');
    console.log(JSON.stringify({ transferred }));
  }
  assert.deepEqual(stack.errors, []);
} finally {
  await stack?.close();
  await worker?.terminate();
  server.close();
}
