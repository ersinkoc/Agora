// Loopback only. A worker keeps forwarding while browser-harness runs the synchronous enrollment CLI.
// Each direction of the node's TCP connection has one finite FIFO. The sender is backpressured
// at capacity. TCP and Node stream buffers sit outside it. No application frames are parsed.
import { createServer, connect } from 'node:net';
import { parentPort, workerData } from 'node:worker_threads';

const { port, mbps, rtt, capacity } = workerData;
const host = '127.0.0.1';
const chunk = 4096;
function direction(source, target) {
  const queue = [];
  let queued = 0;
  let next = 0;
  let ended = false;
  let blocked = false;
  let timer;

  function pump() {
    clearTimeout(timer);
    if (target.destroyed || blocked) return;
    while (queue.length && queue[0].due <= performance.now()) {
      const { bytes } = queue.shift();
      queued -= bytes.length;
      if (!target.write(bytes)) {
        blocked = true;
        target.once('drain', () => { blocked = false; pump(); });
        return;
      }
    }
    while (source.readableLength && queued < capacity) {
      const bytes = source.read(Math.min(chunk, source.readableLength, capacity - queued));
      if (!bytes) break;
      // Serialise at the requested rate, then add half the RTT. Multiple chunks can be in flight.
      next = Math.max(next, performance.now()) + bytes.length * 8 / (mbps * 1000);
      queue.push({ bytes, due: next + rtt / 2 });
      queued += bytes.length;
    }
    if (queue.length) timer = setTimeout(pump, Math.max(0, queue[0].due - performance.now()));
    else if (ended) target.end();
  }
  source.on('readable', pump);
  source.on('end', () => { ended = true; pump(); });
}

const server = createServer({ allowHalfOpen: true, highWaterMark: chunk }, (node) => {
  const hub = connect({ host, port, allowHalfOpen: true, highWaterMark: chunk });
  for (const [source, target] of [[node, hub], [hub, node]]) {
    source.setNoDelay();
    source.on('error', () => target.destroy());
    direction(source, target);
  }
});
server.listen(0, host, () => parentPort.postMessage(server.address().port));
