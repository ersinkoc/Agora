// All connections of a browser share one FIFO per direction on this loopback link.
import { createServer, connect } from 'node:net';
import { parentPort, workerData } from 'node:worker_threads';
const { port, mbps, rtt, capacity } = workerData;
const host = '127.0.0.1';
const chunk = 4096;
let active = false;
const transferred = { main: 0, preview: 0 };
parentPort.on('message', () => {
  active = true;
  parentPort.postMessage(transferred);
});
function direction() {
  const sources = new Set(), queue = [];
  let queued = 0, next = 0, timer;
  function pump() {
    clearTimeout(timer);
    while (queue.length && queue[0].due <= performance.now()) {
      const { pair, bytes } = queue.shift();
      queued -= bytes.length;
      pair.pending--;
      if (!pair.target.destroyed && !pair.target.write(bytes)) {
        pair.blocked = true;
        pair.target.once('drain', () => { pair.blocked = false; pump(); });
      }
    }
    // Rotate after one chunk so no socket monopolizes admission to a full queue.
    while (queued < capacity) {
      let found = false;
      for (const pair of sources) {
        const { source } = pair;
        if (pair.blocked || !source.readableLength) continue;
        const bytes = source.read(Math.min(chunk, source.readableLength, capacity - queued));
        if (!bytes) continue;
        if (active && pair.kind) transferred[pair.kind] += bytes.length;
        sources.delete(pair);
        sources.add(pair);
        next = Math.max(next, performance.now()) + (active ? bytes.length * 8 / (mbps * 1000) : 0);
        queue.push({ pair, bytes, due: next + (active ? rtt / 2 : 0) });
        pair.pending++;
        queued += bytes.length;
        found = true;
        break;
      }
      if (!found) break;
    }
    for (const pair of sources) {
      if (pair.ended && !pair.pending && !pair.source.readableLength) {
        sources.delete(pair);
        pair.target.end();
      }
    }
    if (queue.length) timer = setTimeout(pump, Math.max(0, queue[0].due - performance.now()));
  }
  return (source, target, kind) => {
    const pair = { source, target, kind, pending: 0 };
    sources.add(pair);
    source.setNoDelay();
    source.on('error', () => target.destroy());
    source.on('readable', pump);
    source.on('end', () => { pair.ended = true; pump(); });
    source.on('close', () => { sources.delete(pair); });
  };
}
const up = direction(), down = direction();
async function relay(destination, kind) {
  const server = createServer({ allowHalfOpen: true, highWaterMark: chunk }, (browser) => {
    const hub = connect({ host, port: destination, allowHalfOpen: true, highWaterMark: chunk });
    up(browser, hub);
    down(hub, browser, kind);
  });
  await new Promise(resolve => server.listen(0, host, resolve));
  return server.address().port;
}
parentPort.postMessage([await relay(port, 'main'), await relay(workerData.previewPort, 'preview')]);
