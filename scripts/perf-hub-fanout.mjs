#!/usr/bin/env node
// Hub delivery during local-board churn, in separate processes (t-803; docs/design/performance.md, "Hub delivery during local-board
// churn"). Rebuilt 2026-12-08 from that section's description: the first harness (`load.mjs`) was never checked in.
//
// One run per row: a release hub pinned to two cores with SQLite on disk, synthetic nodes in a producer process (each a real node link
// over mutual TLS, with its own enrolled certificate), and 50 signed-in windows split over reader processes pinned to other cores, all
// over loopback TLS. The nodes seed a board, then offer 78,000 board events at 5,200/s. Measured: the applied rate (to the last
// acknowledgement), the hub's peak RSS and CPU, windows dropped, catch-up delay, recovery of the dropped windows, and whether every
// window ends on the same board. The host's load is sampled before and during the run.
//
//   node scripts/perf-hub-fanout.mjs --bin target/release/agora [--rows 1,2,...|all] [--json out.json]
//
// Needs `apps/web/node_modules` (the generated protocol module's protobufjs) and `taskset`. Pinning: AGORA_FANOUT_HUB_CPUS (default
// 2,4), AGORA_FANOUT_PRODUCER_CPUS (6), AGORA_FANOUT_READER_CPUS (8,10,12), AGORA_FANOUT_MAIN_CPUS (14). Nothing else should run.
// Also: AGORA_FANOUT_TRACE=1 samples where the hub's threads are (state and wchan, every 2 ms); AGORA_FANOUT_WINDOWS and
// AGORA_FANOUT_OFFERED change the window count and the events offered (diagnosis and smoke runs); AGORA_FANOUT_WORK is the parent of
// the run's temporary folder (default the system's), AGORA_FANOUT_KEEP=1 keeps it.
// t-5189: AGORA_FANOUT_SECONDS offers the rate for that long instead (a soak); AGORA_FANOUT_TIMELINE_S (default 10) is how often the
// hub's RSS, drops, WAL frames and file sizes are sampled during the load, and the span of each catch-up bucket; AGORA_FANOUT_SLOW
// windows (the first ones) read at most AGORA_FANOUT_SLOW_KIBPS (default 256) KiB/s, their socket paused in between, and are
// reported apart. t-5298: AGORA_FANOUT_LEGACY_HALF=1 subscribes every odd window as a legacy one (no `local_review_boards`) and reports
// their delays apart (`legacyHalf`).

import './own-node.mjs';
import { spawn, execFileSync } from 'node:child_process';
import { X509Certificate, createHash, randomBytes } from 'node:crypto';
import { EventEmitter } from 'node:events';
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import https from 'node:https';
import net from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import tls from 'node:tls';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..');
const { agora } = await import(join(root, 'apps/web/src/gen/agora.js'));
const v1 = agora.v1;

const STREAM_CONTROL = 0;
const STREAM_EVENTS = 2;
const CONTROL = { HELLO: 0, WELCOME: 1, RESUME: 2, RESUME_OK: 3, SNAPSHOT_REQUIRED: 4, PING: 5, PONG: 6 };
const EVENTS = { EVENT: 0, EVENT_ACK: 1, SUBSCRIBE: 2, SNAPSHOT: 3, POSITIONED_EVENT: 4 };

const LAST_TITLE = 'The final retained card';
const RATE = 5_200;
const SECONDS = Number(process.env.AGORA_FANOUT_SECONDS ?? 0);
const OFFERED = SECONDS > 0 ? RATE * SECONDS : Number(process.env.AGORA_FANOUT_OFFERED ?? 78_000);
const TIMELINE_MS = Number(process.env.AGORA_FANOUT_TIMELINE_S ?? 10) * 1000;
const SLOW = Number(process.env.AGORA_FANOUT_SLOW ?? 0);
const SLOW_KIBPS = Number(process.env.AGORA_FANOUT_SLOW_KIBPS ?? 256);
// t-5298: with AGORA_FANOUT_LEGACY_HALF=1, every odd window subscribes as a legacy one (no `local_review_boards`); a raw row's still
// reads positions only. Their delays are reported apart.
const LEGACY_HALF = process.env.AGORA_FANOUT_LEGACY_HALF === '1';
// The rows use 50; AGORA_FANOUT_WINDOWS (0 to 50) is for telling the hub's ingest apart from its delivery.
const WINDOWS = Number(process.env.AGORA_FANOUT_WINDOWS ?? 50);
const READER_PROCESSES = 10;

// The rows of the 2026-12-04 table, in its order.
const ROWS = [
  { nodes: 1, cards: 2000, mode: 'legacy', intervalMs: 50 },
  { nodes: 1, cards: 2000, mode: 'modern', intervalMs: 50 },
  { nodes: 1, cards: 4095, mode: 'legacy', intervalMs: 10 },
  { nodes: 1, cards: 4095, mode: 'modern', intervalMs: 10 },
  { nodes: 1, cards: 2000, mode: 'raw', intervalMs: 50 },
  { nodes: 100, cards: 4095, mode: 'raw', intervalMs: 10 },
];

// To the orchestrator, waiting until the message has left: a child that exits right after a plain `process.send` can lose a large one.
const tell = (message) => new Promise((r) => process.send(message, r));
const num = (v) => (typeof v === 'number' ? v : v == null ? 0 : v.toNumber());
const now = () => performance.timeOrigin + performance.now();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// --- frames (docs/specs/protocol.md section 1; apps/web/src/net/frame.ts) ---

function putVarint(out, v) {
  let n = v;
  while (n >= 0x80) {
    out.push((n % 0x80) | 0x80);
    n = Math.floor(n / 0x80);
  }
  out.push(n);
}

function getVarint(buf, at) {
  let value = 0;
  for (let i = 0; i < 8; i++) {
    const b = buf[at.pos + i];
    if (b === undefined) throw new Error('truncated varint');
    value += (b & 0x7f) * 2 ** (7 * i);
    if ((b & 0x80) === 0) {
      at.pos += i + 1;
      return value;
    }
  }
  throw new Error('long varint');
}

function encodeFrame(streamId, kind, payload) {
  const head = [];
  putVarint(head, streamId);
  head.push(kind, 0);
  putVarint(head, payload.length);
  return Buffer.concat([Buffer.from(head), payload]);
}

function decodeFrame(buf) {
  const at = { pos: 0 };
  const streamId = getVarint(buf, at);
  const kind = buf[at.pos];
  const flags = buf[at.pos + 1];
  at.pos += 2;
  if (flags & 1) getVarint(buf, at);
  const len = getVarint(buf, at);
  return { streamId, kind, payload: buf.subarray(at.pos, at.pos + len) };
}

// --- a WebSocket client over TLS (RFC 6455, client side): binary messages, ping answered, no extensions ---

class Ws extends EventEmitter {
  constructor(socket) {
    super();
    this.socket = socket;
    this.buf = Buffer.alloc(0);
    this.parts = [];
    this.closed = false;
    socket.on('data', (d) => this.onData(d));
    socket.on('error', (e) => this.end(`socket: ${e.code ?? e.message}`));
    socket.on('close', () => this.end('socket closed'));
  }

  end(reason) {
    if (this.closed) return;
    this.closed = true;
    this.socket.destroy();
    this.emit('close', reason);
  }

  onData(d) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, d]) : d;
    while (this.buf.length >= 2) {
      const b0 = this.buf[0];
      const b1 = this.buf[1];
      let len = b1 & 0x7f;
      let at = 2;
      if (len === 126) {
        if (this.buf.length < 4) return;
        len = this.buf.readUInt16BE(2);
        at = 4;
      } else if (len === 127) {
        if (this.buf.length < 10) return;
        len = Number(this.buf.readBigUInt64BE(2));
        at = 10;
      }
      if (b1 & 0x80) at += 4; // a server never masks; skip it if one did
      if (this.buf.length < at + len) return;
      const payload = this.buf.subarray(at, at + len);
      this.buf = this.buf.subarray(at + len);
      const op = b0 & 0x0f;
      const fin = (b0 & 0x80) !== 0;
      if (op === 0x8) {
        const code = payload.length >= 2 ? payload.readUInt16BE(0) : 0;
        this.send(Buffer.from([0x03, 0xe8]), 0x8);
        this.end(`close ${code} ${payload.subarray(2).toString()}`);
        return;
      }
      if (op === 0x9) {
        this.send(Buffer.from(payload), 0xa);
        continue;
      }
      if (op === 0xa) continue;
      this.parts.push(Buffer.from(payload));
      if (fin) {
        const message = this.parts.length === 1 ? this.parts[0] : Buffer.concat(this.parts);
        this.parts = [];
        this.emit('message', message);
      }
    }
  }

  send(payload, op = 0x2) {
    if (this.closed) return false;
    const len = payload.length;
    const head = len < 126 ? Buffer.alloc(6) : len < 65536 ? Buffer.alloc(8) : Buffer.alloc(14);
    head[0] = 0x80 | op;
    let at;
    if (len < 126) {
      head[1] = 0x80 | len;
      at = 2;
    } else if (len < 65536) {
      head[1] = 0x80 | 126;
      head.writeUInt16BE(len, 2);
      at = 4;
    } else {
      head[1] = 0x80 | 127;
      head.writeBigUInt64BE(BigInt(len), 2);
      at = 10;
    }
    const mask = randomBytes(4);
    mask.copy(head, at);
    const body = Buffer.allocUnsafe(len);
    for (let i = 0; i < len; i++) body[i] = payload[i] ^ mask[i & 3];
    return this.socket.write(Buffer.concat([head, body]));
  }

  frame(streamId, kind, payload) {
    return this.send(encodeFrame(streamId, kind, Buffer.from(payload)));
  }
}

function wsConnect({ port, ca, cert, key, protocols }) {
  return new Promise((resolvePromise, reject) => {
    // A node presents exactly its own certificate (the hub reads a chain of one). OpenSSL builds a chain from the trusted CAs and
    // would send the hub's CA after it, so a node link trusts nothing by configuration and checks the hub's certificate itself.
    const socket = cert
      ? tls.connect({ host: '127.0.0.1', port, servername: 'localhost', cert, key, rejectUnauthorized: false })
      : tls.connect({ host: '127.0.0.1', port, servername: 'localhost', ca });
    socket.setNoDelay(true);
    const wsKey = randomBytes(16).toString('base64');
    let head = Buffer.alloc(0);
    const fail = (e) => reject(new Error(`websocket: ${e.message ?? e}`));
    socket.once('error', fail);
    socket.once('secureConnect', () => {
      if (cert) {
        const peer = socket.getPeerX509Certificate();
        if (!peer?.verify(new X509Certificate(ca).publicKey) || !peer.checkHost('localhost')) {
          socket.destroy();
          reject(new Error('the hub presented a certificate its CA did not sign'));
          return;
        }
      }
      socket.write(
        [
          'GET / HTTP/1.1',
          `Host: localhost:${port}`,
          ...(protocols ? [`Origin: https://localhost:${port}`] : []),
          'Upgrade: websocket',
          'Connection: Upgrade',
          `Sec-WebSocket-Key: ${wsKey}`,
          'Sec-WebSocket-Version: 13',
          ...(protocols ? [`Sec-WebSocket-Protocol: ${protocols.join(', ')}`] : []),
          '',
          '',
        ].join('\r\n'),
      );
    });
    const onData = (d) => {
      head = Buffer.concat([head, d]);
      const end = head.indexOf('\r\n\r\n');
      if (end < 0) return;
      socket.off('data', onData);
      socket.off('error', fail);
      const status = head.subarray(0, head.indexOf('\r\n')).toString();
      if (!/^HTTP\/1\.1 101/.test(status)) {
        socket.destroy();
        reject(new Error(`websocket upgrade refused: ${status}`));
        return;
      }
      const ws = new Ws(socket);
      resolvePromise(ws);
      const rest = head.subarray(end + 4);
      if (rest.length) ws.onData(rest);
    };
    socket.on('data', onData);
  });
}

// Frames of one connection in arrival order, as an async queue.
function frames(ws) {
  const queue = [];
  let waiting = null;
  let ended = null;
  ws.on('message', (m) => {
    const f = decodeFrame(m);
    f.at = now();
    f.bytes = m.length;
    if (waiting) {
      const w = waiting;
      waiting = null;
      w(f);
    } else queue.push(f);
  });
  ws.on('close', (reason) => {
    ended = reason;
    if (waiting) {
      const w = waiting;
      waiting = null;
      w(null);
    }
  });
  return {
    next: (ms) =>
      queue.length
        ? Promise.resolve(queue.shift())
        : ended !== null
          ? Promise.resolve(null)
          : new Promise((r) => {
              const t = ms ? setTimeout(() => { waiting = null; r(undefined); }, ms) : null;
              waiting = (f) => { if (t) clearTimeout(t); r(f); };
            }),
    reason: () => ended,
  };
}

// --- the board's content (as crates/agora-hub/src/server/client/legacy_refresh_measure.rs builds it) ---

function cardsOf(row, node) {
  const ids = [];
  for (let id = 1; id <= row.cards; id++) if ((id - 1) % row.nodes === node) ids.push(id);
  return ids;
}

function change(producerId, seq, task, writable) {
  return v1.Event.encode({
    producerId,
    seq,
    atMs: Math.floor(now()),
    localTaskBoardChanged: { projectId: 'p', revision: seq, state: writable ? 1 : 0, ...task },
  }).finish();
}

const upsert = (id, title) => ({ upsert: { taskId: id, title } });

// The marker card (each board's first) carries "Updated card <batch>", and the last batch's carries LAST_TITLE: a window that shows
// it has seen that batch, whatever it is sent (events, or a legacy window's replacement snapshot).
function batchOf(title) {
  if (title === LAST_TITLE) return Infinity;
  const m = /^Updated card (\d+)$/.exec(title);
  return m ? Number(m[1]) : 0;
}

// --- producer process: the nodes ---

async function producer(config) {
  const { port, row, nodes, batches, perBatch } = config;
  const links = [];
  for (const n of nodes) {
    const ws = await wsConnect({ port, ca: n.ca, cert: n.cert, key: n.key });
    const f = frames(ws);
    ws.frame(STREAM_CONTROL, CONTROL.HELLO, v1.Hello.encode({ role: v1.Role.ROLE_NODE, protocolGenerations: [1], build: 'perf-hub-fanout' }).finish());
    const welcome = await f.next(10_000);
    if (!welcome || welcome.kind !== CONTROL.WELCOME) throw new Error(`node ${n.id}: no welcome (${f.reason()})`);
    ws.frame(STREAM_CONTROL, CONTROL.RESUME, v1.Resume.encode({ lastAckedSeq: 0 }).finish());
    const ok = await f.next(10_000);
    if (!ok || ok.kind !== CONTROL.RESUME_OK) throw new Error(`node ${n.id}: no resume (${f.reason()})`);
    const link = { id: n.id, ws, seq: num(v1.ResumeOk.decode(ok.payload).fromSeq) - 1, acked: 0, closed: null, cards: cardsOf(row, n.index) };
    links.push(link);
    ws.on('message', (m) => {
      const fr = decodeFrame(m);
      if (fr.streamId === STREAM_EVENTS && fr.kind === EVENTS.EVENT_ACK) {
        link.acked = Math.max(link.acked, num(v1.EventAck.decode(fr.payload).upToSeq));
        link.ackedAt = now();
      } else if (fr.streamId === STREAM_CONTROL && fr.kind === CONTROL.PING) ws.frame(STREAM_CONTROL, CONTROL.PONG, fr.payload);
    });
    ws.on('close', (reason) => { link.closed = reason; });
    // Keeps the link from looking silent to the hub.
    setInterval(() => ws.frame(STREAM_CONTROL, CONTROL.PING, Buffer.alloc(0)), 5_000).unref();
  }
  const acked = async (deadlineMs) => {
    const end = now() + deadlineMs;
    while (links.some((l) => l.acked < l.seq)) {
      const lost = links.find((l) => l.closed);
      if (lost) throw new Error(`node ${lost.id} lost its link: ${lost.closed}`);
      if (now() > end) throw new Error('acknowledgements did not arrive');
      await sleep(2);
    }
  };
  // The seed: each node's checkout, then its cards.
  for (const l of links) {
    l.seq += 1;
    l.ws.frame(STREAM_EVENTS, EVENTS.EVENT, v1.Event.encode({
      producerId: l.id,
      seq: l.seq,
      checkoutDiscovered: { nodeId: l.id, checkoutId: `repo-${l.id}`, projectId: 'p', path: `/project-${l.id}` },
    }).finish());
    for (const [i, id] of l.cards.entries()) {
      l.seq += 1;
      l.ws.frame(STREAM_EVENTS, EVENTS.EVENT, change(l.id, l.seq, upsert(`t-${id}`, `Card ${id} ${'existing project task '.repeat(4)}`), i === 0));
    }
  }
  await acked(120_000);
  await tell({ type: 'seeded' });
  await new Promise((r) => process.once('message', r));

  // The load: batch k at start + k * interval (sent at once when late), each from one node (rotating with more than one).
  const sentAt = [];
  const start = now();
  for (let batch = 1; batch <= batches; batch++) {
    const due = start + (batch - 1) * row.intervalMs;
    const wait = due - now();
    if (wait > 1) await sleep(wait);
    const l = links[(batch - 1) % links.length];
    const round = Math.floor((batch - 1) / links.length);
    const others = l.cards.length - 1;
    const parts = [];
    for (let offset = 0; offset < perBatch - 3; offset++) {
      const card = l.cards[1 + ((round * (perBatch - 3) + offset) % others)];
      l.seq += 1;
      parts.push(change(l.id, l.seq, upsert(`t-${card}`, `Card ${card} in batch ${batch}, update ${offset}`), false));
    }
    const transient = `t-transient-${l.id}`;
    for (const task of [
      upsert(`t-${l.cards[0]}`, batch === batches ? LAST_TITLE : `Updated card ${batch}`),
      upsert(transient, `Transient card ${batch}`),
      { removeTaskId: transient },
    ]) {
      l.seq += 1;
      parts.push(change(l.id, l.seq, task, false));
    }
    for (const p of parts) l.ws.frame(STREAM_EVENTS, EVENTS.EVENT, p);
    sentAt.push(now());
    const lost = links.find((x) => x.closed);
    if (lost) throw new Error(`node ${lost.id} lost its link during the load: ${lost.closed}`);
  }
  const lastSent = now();
  await acked(300_000);
  const lastAck = Math.max(...links.map((l) => l.ackedAt));
  await tell({ type: 'done', start, lastSent, lastAck, sentAt });
  await new Promise((r) => process.once('message', r));
  for (const l of links) l.ws.end('done');
}

// --- reader process: windows ---

function windowState(index, mode) {
  return { index, mode, cards: new Map(), pos: 0, seen: 0, tb: [], tat: [], frames: 0, bytes: 0, snapshots: 0, largestSnapshot: 0, closed: null, closedAt: null, firstSnapshotPos: 0 };
}

function applySnapshot(w, payload) {
  const s = v1.Snapshot.decode(payload);
  w.cards = new Map((s.tasks ?? []).map((t) => [t.taskId, t.title]));
  w.pos = num(s.pos);
  for (const title of w.cards.values()) w.seen = Math.max(w.seen, batchOf(title));
  return w.pos;
}

function applyEvent(w, payload, at) {
  const e = v1.PositionedEvent.decode(payload);
  w.pos = num(e.pos);
  const ev = e.event;
  if (!ev) return;
  let title = null;
  if (w.mode === 'legacy' && ev.taskChanged) {
    w.cards.set(ev.taskChanged.taskId, ev.taskChanged.title);
    title = ev.taskChanged.title;
  } else if (w.mode !== 'legacy' && ev.localTaskBoardChanged) {
    const c = ev.localTaskBoardChanged;
    if (c.upsert) {
      w.cards.set(c.upsert.taskId, c.upsert.title);
      title = c.upsert.title;
    } else if (c.removeTaskId) w.cards.delete(c.removeTaskId);
  }
  if (title !== null) {
    const b = batchOf(title);
    if (b > w.seen) {
      w.seen = b;
      seenAt(w, b, at);
    }
  }
}

// When a window first showed each batch: two flat arrays, so a 30-minute soak keeps millions of them cheaply (t-5189).
function seenAt(w, batch, at) {
  w.tb.push(batch);
  w.tat.push(at);
}

// Catch-up delays as a histogram (t-5189): 0.1 ms bins below 1 s, 1 ms bins above, so readers send counts, not every delay.
const delayBin = (d) => (d < 1000 ? Math.max(0, Math.floor(d * 10)) : 10_000 + Math.min(3_600_000, Math.floor(d - 1000)));
const binValue = (bin) => (bin < 10_000 ? bin / 10 : bin - 10_000 + 1000);

function addDelay(acc, kind, bucket, d) {
  const bin = delayBin(d);
  acc[kind][bin] = (acc[kind][bin] ?? 0) + 1;
  acc.max[kind] = Math.max(acc.max[kind] ?? -Infinity, d);
  const into = (acc.buckets[bucket] ??= { normal: {}, slow: {}, legacy: {} })[kind];
  into[bin] = (into[bin] ?? 0) + 1;
}

// Each batch's delay to the first moment the window showed it (or a later batch), from when the producer sent it.
function foldDelays(acc, w, sentAt, start, bucketMs) {
  const kind = w.slow ? 'slow' : w.half ? 'legacy' : 'normal';
  let k = 0;
  for (let b = 1; b <= sentAt.length; b++) {
    while (k < w.tb.length && w.tb[k] < b) k++;
    if (k >= w.tb.length) break;
    addDelay(acc, kind, Math.floor((sentAt[b - 1] - start) / bucketMs), w.tat[k] - sentAt[b - 1]);
  }
}

function mergeHist(into, from) {
  for (const [bin, n] of Object.entries(from)) into[bin] = (into[bin] ?? 0) + n;
}

function histStats(h, max) {
  const bins = Object.keys(h).map(Number).sort((a, b) => a - b);
  const total = bins.reduce((a, b) => a + h[b], 0);
  if (!total) return null;
  const at = (p) => {
    const want = Math.max(1, Math.ceil((total * p) / 100));
    let seen = 0;
    for (const b of bins) {
      seen += h[b];
      if (seen >= want) return +binValue(b).toFixed(1);
    }
    return null;
  };
  return { p50: at(50), p95: at(95), max: max === null || max === undefined ? null : +max.toFixed(1), samples: total };
}

// t-5189: a window on a slow link. The reader takes at most `bytesPerSecond` off the socket, in 100 ms steps, and pauses it in
// between, so the TCP window fills and the hub's sends to it back up as they would over the link.
function throttle(socket, bytesPerSecond) {
  const step = bytesPerSecond / 10;
  let budget = step;
  const tick = setInterval(() => {
    budget = Math.min(step, budget + step);
    if (budget > 0 && socket.isPaused()) socket.resume();
  }, 100);
  tick.unref();
  socket.on('data', (d) => {
    budget -= d.length;
    if (budget <= 0) socket.pause();
  });
  socket.once('close', () => clearInterval(tick));
}

// A raw reader skips bodies: only the position (field 1 of `PositionedEvent`, a varint written first).
function rawPos(payload) {
  if (payload[0] !== 0x08) return null;
  return getVarint(payload, { pos: 1 });
}

function subscribeFrame(mode, afterPos, legacySub = mode === 'legacy') {
  return v1.Subscribe.encode({ ...(afterPos !== undefined ? { afterPos } : {}), localReviewBoards: !legacySub }).finish();
}

async function openWindow({ port, ca, token }, mode, afterPos, legacySub) {
  const ws = await wsConnect({ port, ca, protocols: ['agora.v1', `agora.bearer.${token}`] });
  ws.frame(STREAM_EVENTS, EVENTS.SUBSCRIBE, subscribeFrame(mode, afterPos, legacySub));
  return ws;
}

// Reads a fresh window's frames until its snapshot (and anything at that position) arrives; returns its board's digest and position.
async function freshBoard(hub, mode) {
  const ws = await openWindow(hub, mode);
  const f = frames(ws);
  const w = windowState(-1, mode);
  for (;;) {
    const fr = await f.next(20_000);
    if (!fr) throw new Error(`fresh window: ${fr === undefined ? 'no snapshot in 20 s' : f.reason()}`);
    if (fr.streamId !== STREAM_EVENTS) continue;
    if (fr.kind === EVENTS.SNAPSHOT) {
      applySnapshot(w, fr.payload);
      break;
    }
  }
  // Boards that did not fit the snapshot follow it at its position.
  for (;;) {
    const fr = await f.next(300);
    if (!fr) break;
    if (fr.streamId === STREAM_EVENTS && fr.kind === EVENTS.POSITIONED_EVENT) applyEvent(w, fr.payload, fr.at);
  }
  ws.end('done');
  return { pos: w.pos, digest: digest(w.cards), cards: w.cards.size };
}

function digest(cards) {
  return createHash('sha256').update([...cards.values()].sort().join('\n')).digest('hex').slice(0, 16);
}

function follow(w, ws) {
  ws.on('message', (m) => {
    const at = now();
    w.frames += 1;
    w.bytes += m.length;
    const fr = decodeFrame(m);
    if (fr.streamId === STREAM_CONTROL && fr.kind === CONTROL.PING) {
      ws.frame(STREAM_CONTROL, CONTROL.PONG, fr.payload);
      return;
    }
    if (fr.streamId === STREAM_CONTROL && fr.kind === CONTROL.SNAPSHOT_REQUIRED) {
      w.snapshotRequired = true;
      return;
    }
    if (fr.streamId !== STREAM_EVENTS) return;
    if (fr.kind === EVENTS.SNAPSHOT) {
      w.snapshots += 1;
      w.largestSnapshot = Math.max(w.largestSnapshot, m.length);
      if (w.mode === 'raw') {
        w.pos = num(v1.Snapshot.decode(fr.payload).pos);
        return;
      }
      const before = w.seen;
      applySnapshot(w, fr.payload);
      if (w.seen > before) seenAt(w, w.seen, at);
    } else if (fr.kind === EVENTS.POSITIONED_EVENT) {
      if (w.mode === 'raw') {
        const p = rawPos(fr.payload);
        if (p !== null) w.pos = p;
      } else applyEvent(w, fr.payload, at);
    }
  });
}

async function readers(config) {
  const { hub, mode, indices, cards, slow, slowBytesPerSecond } = config;
  const windows = [];
  await Promise.all(indices.map(async (index) => {
    const half = LEGACY_HALF && index % 2 === 1;
    const w = windowState(index, half && mode === 'modern' ? 'legacy' : mode);
    w.half = half;
    const ws = await openWindow(hub, w.mode, undefined, half || w.mode === 'legacy');
    w.slow = slow.includes(index);
    if (w.slow) throttle(ws.socket, slowBytesPerSecond);
    follow(w, ws);
    ws.on('close', (reason) => {
      if (w.closed === null) {
        w.closed = reason;
        w.closedAt = now();
      }
    });
    w.ws = ws;
    const end = now() + 30_000;
    while (w.snapshots === 0) {
      if (w.closed !== null || now() > end) throw new Error(`window ${index}: no first snapshot (${w.closed ?? 'timeout'})`);
      await sleep(5);
    }
    w.firstSnapshotPos = w.pos;
    windows.push(w);
  }));
  // Boards past the snapshot's room arrive as events at its position: let them land before saying ready.
  await sleep(500);
  const short = windows.filter((w) => w.mode !== 'raw' && w.cards.size < cards);
  // What the load brings is counted from here.
  for (const w of windows) Object.assign(w, { frames: 0, bytes: 0, snapshots: 0, largestSnapshot: 0 });
  await tell({ type: 'ready', short: short.map((w) => [w.index, w.cards.size]) });

  const final = await new Promise((r) => process.once('message', r));
  const delays = { normal: {}, slow: {}, legacy: {}, max: { normal: null, slow: null, legacy: null }, buckets: {} };
  for (const w of windows) foldDelays(delays, w, final.sentAt, final.start, final.bucketMs);
  // Windows still open: wait until they reach the final position.
  const reach = async (w, end) => {
    while (w.pos < final.pos && !w.ws.closed && now() < end) await sleep(5);
    return w.pos >= final.pos;
  };
  const results = await Promise.all(windows.map(async (w) => {
    const out = { index: w.index, slow: w.slow, half: !!w.half, frames: w.frames, bytes: w.bytes, snapshots: w.snapshots, largestSnapshot: w.largestSnapshot, closed: w.closed, closedAt: w.closedAt, posAtClose: w.closed ? w.pos : null };
    if (!w.closed) {
      out.reached = await reach(w, now() + 30_000);
      out.endedAt = now();
      if (w.mode === 'raw') {
        const fresh = await freshBoard(hub, 'modern');
        out.digest = fresh.digest;
        out.recovery = 'open';
      } else out.digest = digest(w.cards);
      w.ws.end('done');
      return out;
    }
    // Dropped: a decoding window resumes by its cursor; a raw one, which kept no cards, checks a fresh snapshot.
    if (w.mode === 'raw') {
      const fresh = await freshBoard(hub, 'modern');
      Object.assign(out, { recovery: 'fresh snapshot', reached: fresh.pos >= final.pos, digest: fresh.digest });
      return out;
    }
    const rw = windowState(w.index, w.mode);
    rw.cards = w.cards;
    rw.pos = w.pos;
    rw.seen = w.seen;
    const ws = await openWindow(hub, w.mode, w.pos, w.half || w.mode === 'legacy');
    rw.ws = ws;
    follow(rw, ws);
    out.reached = await reach(rw, now() + 30_000);
    out.recovery = rw.snapshotRequired ? 'snapshot required' : rw.snapshots > 0 ? 'cursor, snapshot' : 'cursor, events';
    out.digest = digest(rw.cards);
    ws.end('done');
    return out;
  }));
  await tell({ type: 'results', results, delays });
}

// --- trace process: where the hub's threads are, sampled from /proc (perf needs privileges this harness does not ask for): running,
// or the kernel function a waiting thread sleeps in (`wchan`; `syscall` needs ptrace rights over the hub) ---

async function trace({ pid, everyMs }) {
  const tally = {};
  let samples = 0;
  let stop = false;
  process.once('message', () => { stop = true; });
  while (!stop) {
    samples += 1;
    let tids = [];
    try {
      tids = readdirSync(`/proc/${pid}/task`);
    } catch {
      break;
    }
    for (const tid of tids) {
      try {
        const stat = readFileSync(`/proc/${pid}/task/${tid}/stat`, 'utf8');
        const name = stat.slice(stat.indexOf('(') + 1, stat.lastIndexOf(')'));
        const state = stat.slice(stat.lastIndexOf(') ') + 2, stat.lastIndexOf(') ') + 3);
        let where = state === 'R' ? 'running' : state;
        if (state !== 'R') where = `${state} ${readFileSync(`/proc/${pid}/task/${tid}/wchan`, 'utf8') || '?'}`;
        const key = `${name}#${tid}`;
        tally[key] ??= {};
        tally[key][where] = (tally[key][where] ?? 0) + 1;
      } catch {
        // the thread ended
      }
    }
    await sleep(everyMs);
  }
  await tell({ type: 'trace', samples, tally });
}

// --- the orchestrating process ---

function freePort() {
  return new Promise((r) => {
    const s = net.createServer();
    s.listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => r(port));
    });
  });
}

function request(port, ca, method, path, body, token) {
  const data = body ? Buffer.from(JSON.stringify(body)) : null;
  return new Promise((r, reject) => {
    const req = https.request({ host: '127.0.0.1', port, servername: 'localhost', ca, method, path, headers: {
      origin: `https://localhost:${port}`,
      ...(data ? { 'content-type': 'application/json', 'content-length': data.length } : {}),
      ...(token ? { authorization: `Bearer ${token}` } : {}),
    } }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => r({ status: res.statusCode, body: Buffer.concat(chunks).toString() }));
    });
    req.on('error', reject);
    if (data) req.write(data);
    req.end();
  });
}

function threadTicks(pid) {
  const out = {};
  for (const tid of readdirSync(`/proc/${pid}/task`)) {
    try {
      const raw = readFileSync(`/proc/${pid}/task/${tid}/stat`, 'utf8');
      const name = raw.slice(raw.indexOf('(') + 1, raw.lastIndexOf(')'));
      const f = raw.slice(raw.lastIndexOf(') ') + 2).split(' ');
      out[tid] = { name, ticks: Number(f[11]) + Number(f[12]) };
    } catch {
      // the thread ended
    }
  }
  return out;
}

function procIo(pid) {
  const io = readFileSync(`/proc/${pid}/io`, 'utf8');
  const v = (k) => Number(new RegExp(`^${k}: (\\d+)`, 'm').exec(io)?.[1] ?? 0);
  return { syscw: v('syscw'), wchar: v('wchar') };
}

// Send queue of the hub's window sockets and receive queue of the readers' (bytes), from `ss`.
function socketQueues(port) {
  let hubSend = 0;
  let readerRecv = 0;
  try {
    for (const line of execFileSync('ss', ['-tnH', 'state', 'established']).toString().split('\n')) {
      const f = line.trim().split(/\s+/);
      if (f.length < 4) continue;
      const [recv, send, local, peer] = [Number(f[0]), Number(f[1]), f[2], f[3]];
      if (local.endsWith(`:${port}`)) hubSend = Math.max(hubSend, send);
      else if (peer.endsWith(`:${port}`)) readerRecv = Math.max(readerRecv, recv);
    }
  } catch {
    // no ss: the queues stay unmeasured (0)
  }
  return { hubSend, readerRecv };
}

function procStat(pid) {
  const status = readFileSync(`/proc/${pid}/status`, 'utf8');
  const kb = (k) => Number(new RegExp(`^${k}:\\s+(\\d+)`, 'm').exec(status)?.[1] ?? 0);
  const stat = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1].split(' ');
  return { rssKb: kb('VmRSS'), hwmKb: kb('VmHWM'), cpuTicks: Number(stat[11]) + Number(stat[12]) };
}

function cpuTimes() {
  const out = {};
  for (const line of readFileSync('/proc/stat', 'utf8').split('\n')) {
    const m = /^cpu(\d+) (.*)$/.exec(line);
    if (!m) continue;
    const f = m[2].trim().split(/\s+/).map(Number);
    const idle = f[3] + f[4];
    out[m[1]] = { busy: f.reduce((a, b) => a + b, 0) - idle, total: f.reduce((a, b) => a + b, 0) };
  }
  return out;
}

const load1 = () => Number(readFileSync('/proc/loadavg', 'utf8').split(' ')[0]);

function cpuList(s) {
  return s.split(',').flatMap((p) => {
    const [a, b] = p.split('-').map(Number);
    return b === undefined ? [a] : Array.from({ length: b - a + 1 }, (_, i) => a + i);
  });
}

function child(cpus, role) {
  const p = spawn('taskset', ['-c', cpus, process.execPath, fileURLToPath(import.meta.url), '--role', role], { stdio: ['ignore', 'inherit', 'inherit', 'ipc'] });
  const messages = [];
  const waiters = [];
  // A child that ends, however (an error, a signal), fails whatever waits on it now or later: a run never hangs on a lost child.
  let exited = null;
  p.on('message', (m) => (waiters.length ? waiters.shift()(m) : messages.push(m)));
  p.on('exit', (code, signal) => {
    exited = { type: 'exit', code, signal };
    say(`${role} ${p.pid} exited ${code ?? signal}`);
    for (const w of waiters.splice(0)) w(exited);
  });
  return {
    p,
    next: (type) => new Promise((r, reject) => {
      const take = (m) => (m.type === 'exit' ? reject(new Error(`${role} exited ${m.code ?? m.signal} before ${type}`)) : m.type === type ? r(m) : reject(new Error(`${role}: expected ${type}, got ${m.type}`)));
      if (messages.length) take(messages.shift());
      else if (exited) take(exited);
      else waiters.push(take);
    }),
  };
}

// Where a run is, on stderr (a run that stalls says at which step).
const say = (line) => console.error(`${new Date().toISOString().slice(11, 23)} ${line}`);

async function runRow(bin, number, row) {
  const hubCpus = process.env.AGORA_FANOUT_HUB_CPUS ?? '2,4';
  const producerCpus = process.env.AGORA_FANOUT_PRODUCER_CPUS ?? '6';
  const readerCpus = cpuList(process.env.AGORA_FANOUT_READER_CPUS ?? '8,10,12');
  const work = mkdtempSync(join(process.env.AGORA_FANOUT_WORK ?? tmpdir(), 'agora-fanout-'));
  const children = [];
  const stop = () => {
    for (const c of children) if (c.exitCode === null && c.signalCode === null) c.kill('SIGKILL');
  };
  process.once('SIGINT', () => { stop(); rmSync(work, { recursive: true, force: true }); process.exit(130); });
  try {
    const port = await freePort();
    const hubDir = join(work, 'hub');
    const env = { ...process.env, AGORA_HOME: join(work, 'home'), AGORA_LANG: 'en' };
    const run = (args, home) => execFileSync(bin, args, { env: home ? { ...env, AGORA_HOME: home } : env }).toString();
    const hub = spawn('taskset', ['-c', hubCpus, bin, 'hub', 'run', '--listen', `127.0.0.1:${port}`, '--hub-dir', hubDir, '--metrics'], { env, stdio: ['ignore', 'ignore', 'inherit'] });
    children.push(hub);
    for (let i = 0; ; i++) {
      if (hub.exitCode !== null) throw new Error(`hub exited ${hub.exitCode}`);
      const up = await new Promise((r) => {
        const s = net.connect(port, '127.0.0.1');
        s.once('connect', () => { s.destroy(); r(true); });
        s.once('error', () => r(false));
      });
      if (up) break;
      if (i > 300) throw new Error('the hub did not listen');
      await sleep(100);
    }
    await sleep(500);
    say(`hub ${hub.pid} listens on ${port}`);
    const ca = readFileSync(join(hubDir, 'ca.pem'));
    const nodes = [];
    for (let i = 0; i < row.nodes; i++) {
      const home = join(work, `n${i}`);
      mkdirSync(home, { recursive: true });
      const code = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
      run(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', `n${i}`], home);
      const link = (f) => readFileSync(join(home, 'link', f)).toString();
      nodes.push({ id: `n${i}`, index: i, ca: link('ca.pem'), cert: link('cert.pem'), key: link('key.pem') });
    }
    say(`${row.nodes} node(s) enrolled`);
    const login = run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1];
    const session = await request(port, ca, 'POST', '/api/session', { code: login });
    if (session.status !== 200) throw new Error(`sign-in: ${session.status} ${session.body}`);
    const token = JSON.parse(session.body).token;
    const metrics = async () => (await request(port, ca, 'GET', '/api/metrics', null, token)).body;
    const drops = async () => Number(/^agora_hub_subscribers_dropped_total (\d+)/m.exec(await metrics())?.[1] ?? NaN);
    // The hub's ingest timings (ingest's wait for the hub's lock, and its work), as sum and count.
    const timings = (text) => Object.fromEntries(['lock_wait', 'ingest'].flatMap((k) => ['sum', 'count'].map((p) => [`${k}_${p}`, Number(new RegExp(`^agora_hub_${k}_seconds_${p} (\\S+)`, 'm').exec(text)?.[1] ?? NaN)])));

    const perBatch = (RATE * row.intervalMs) / 1000;
    const batches = OFFERED / perBatch;
    const prod = child(producerCpus, 'producer');
    children.push(prod.p);
    prod.p.send({ port, row, nodes, batches, perBatch });
    await prod.next('seeded');
    say('seeded');

    const hubInfo = { port, ca: ca.toString(), token };
    const readerProcs = [];
    const processes = Math.min(READER_PROCESSES, WINDOWS);
    for (let r = 0; r < processes; r++) {
      const c = child(String(readerCpus[r % readerCpus.length]), 'readers');
      children.push(c.p);
      const indices = Array.from({ length: WINDOWS }, (_, i) => i).filter((i) => i % processes === r);
      c.p.send({ hub: hubInfo, mode: row.mode, indices, cards: row.cards, slow: Array.from({ length: SLOW }, (_, i) => i), slowBytesPerSecond: SLOW_KIBPS * 1024 });
      readerProcs.push(c);
    }
    const ready = await Promise.all(readerProcs.map((c) => c.next('ready')));
    say('windows ready');
    const short = ready.flatMap((r) => r.short);
    if (short.length) throw new Error(`windows without the whole seeded board: ${JSON.stringify(short.slice(0, 5))}`);

    // The host before the load: one second of samples.
    const cpu0 = cpuTimes();
    await sleep(1000);
    const cpu1 = cpuTimes();
    const loadBefore = load1();
    const idle = (a, b) => Object.fromEntries(Object.keys(b).map((k) => [k, (b[k].busy - a[k].busy) / Math.max(1, b[k].total - a[k].total)]));
    const before = idle(cpu0, cpu1);

    const timings0 = timings(await metrics());
    const hub0 = procStat(hub.pid);
    const threads0 = threadTicks(hub.pid);
    const io0 = procIo(hub.pid);
    const readers0 = readerProcs.map((c) => procStat(c.p.pid).cpuTicks);
    const loads = [];
    const queues = { hubSendMax: 0, readerRecvMax: 0 };
    let firstDrop = null;
    let sampling = true;
    const t0 = now();
    const sampler = (async () => {
      while (sampling) {
        loads.push(load1());
        if (firstDrop === null) {
          const d = await drops().catch(() => NaN);
          if (d > 0) firstDrop = now() - t0;
        }
        const q = socketQueues(port);
        queues.hubSendMax = Math.max(queues.hubSendMax, q.hubSend);
        queues.readerRecvMax = Math.max(queues.readerRecvMax, q.readerRecv);
        await sleep(100);
      }
    })();
    // t-5189: what grows over the load, every TIMELINE_MS: the hub's RSS, windows dropped, the WAL (`agora_hub_wal_uncopied_frames`
    // from t-5140's checkpoint, or the first build's `agora_hub_wal_frames`; absent before it) and the store's files.
    const timeline = [];
    const gauge = (text, name) => {
      const v = new RegExp(`^${name} (\\S+)`, 'm').exec(text)?.[1];
      return v === undefined ? null : Number(v);
    };
    const mib = (f) => {
      try {
        return +(statSync(join(hubDir, f)).size / 1048576).toFixed(1);
      } catch {
        return null;
      }
    };
    const timelineSampler = (async () => {
      while (sampling) {
        const text = await metrics().catch(() => '');
        timeline.push({
          s: +((now() - t0) / 1000).toFixed(1),
          rssMiB: +(procStat(hub.pid).rssKb / 1024).toFixed(1),
          drops: gauge(text, 'agora_hub_subscribers_dropped_total'),
          walFrames: gauge(text, 'agora_hub_wal_frames'),
          walUncopiedFrames: gauge(text, 'agora_hub_wal_uncopied_frames'),
          dbMiB: mib('hub.db'),
          walMiB: mib('hub.db-wal'),
          load: load1(),
        });
        const next = now() + TIMELINE_MS;
        while (sampling && now() < next) await sleep(100);
      }
    })();
    const tracer = process.env.AGORA_FANOUT_TRACE ? child(process.env.AGORA_FANOUT_MAIN_CPUS ?? '14', 'trace') : null;
    if (tracer) {
      children.push(tracer.p);
      tracer.p.send({ pid: hub.pid, everyMs: 2 });
    }
    const cpuStart = cpuTimes();
    prod.p.send({ type: 'go' });
    say('load offered');
    const done = await prod.next('done');
    say('load acknowledged');
    const cpuEnd = cpuTimes();
    sampling = false;
    await sampler;
    await timelineSampler;
    const hub1 = procStat(hub.pid);
    const threads1 = threadTicks(hub.pid);
    const io1 = procIo(hub.pid);
    const readers1 = readerProcs.map((c) => procStat(c.p.pid).cpuTicks);
    const during = idle(cpuStart, cpuEnd);
    const loadSeconds = (done.lastAck - done.start) / 1000;
    const timings1 = timings(await metrics());
    let traced = null;
    if (tracer) {
      tracer.p.send({ type: 'stop' });
      const t = await tracer.next('trace');
      // Per thread that ran at all: its share of samples in each place, largest first.
      traced = { samples: t.samples, threads: Object.entries(t.tally)
        .filter(([, w]) => w.running)
        .map(([thread, w]) => [thread, Object.entries(w).sort((a, b) => b[1] - a[1]).map(([k, n]) => `${k} ${((100 * n) / t.samples).toFixed(1)}%`)]) };
    }
    const per = (k) => (timings1[`${k}_sum`] - timings0[`${k}_sum`]) / Math.max(1, timings1[`${k}_count`] - timings0[`${k}_count`]);

    const reference = await freshBoard(hubInfo, 'modern');
    for (const c of readerProcs) c.p.send({ type: 'final', pos: reference.pos, digest: reference.digest, sentAt: done.sentAt, start: done.start, bucketMs: TIMELINE_MS });
    say('final board read');
    const answers = await Promise.all(readerProcs.map((c) => c.next('results')));
    const results = answers.flatMap((r) => r.results);
    const delays = { normal: {}, slow: {}, legacy: {}, max: { normal: null, slow: null, legacy: null }, buckets: {} };
    for (const { delays: d } of answers) {
      for (const kind of ['normal', 'slow', 'legacy']) {
        mergeHist(delays[kind], d[kind]);
        if (d.max[kind] !== null) delays.max[kind] = Math.max(delays.max[kind] ?? -Infinity, d.max[kind]);
      }
      for (const [bucket, b] of Object.entries(d.buckets)) {
        const into = (delays.buckets[bucket] ??= { normal: {}, slow: {}, legacy: {} });
        mergeHist(into.normal, b.normal);
        mergeHist(into.slow, b.slow);
        mergeHist(into.legacy, b.legacy ?? {});
      }
    }
    say('windows checked');
    const metricDrops = await drops();
    prod.p.send({ type: 'end' });

    const dropped = results.filter((r) => r.closed);
    const harnessCpus = new Set([...cpuList(hubCpus), ...cpuList(producerCpus), ...readerCpus, ...cpuList(process.env.AGORA_FANOUT_MAIN_CPUS ?? '14')]);
    const otherBusy = (u) => {
      const others = Object.entries(u).filter(([k]) => !harnessCpus.has(Number(k)));
      return others.reduce((a, [, v]) => a + v, 0) / Math.max(1, others.length);
    };
    const ticks = 100;
    const elapsed = (done.lastAck - done.start) / 1000;
    return {
      row: number,
      windows: WINDOWS,
      ...row,
      offered: OFFERED,
      offeredRate: Math.round(OFFERED / ((done.lastSent - done.start + row.intervalMs) / 1000)),
      applied: Math.round(OFFERED / elapsed),
      hubPeakRssMiB: +(hub1.hwmKb / 1024).toFixed(1),
      hubCpuSeconds: +((hub1.cpuTicks - hub0.cpuTicks) / ticks).toFixed(2),
      drops: dropped.length,
      dropMetric: metricDrops,
      firstDropSeconds: firstDrop === null ? null : +(firstDrop / 1000).toFixed(2),
      closedSeconds: dropped.length ? [Math.min(...dropped.map((r) => r.closedAt)), Math.max(...dropped.map((r) => r.closedAt))].map((t) => +((t - done.start) / 1000).toFixed(2)) : null,
      recovered: results.filter((r) => r.reached).length,
      recovery: Object.entries(results.reduce((a, r) => ({ ...a, [r.recovery ?? 'open']: (a[r.recovery ?? 'open'] ?? 0) + 1 }), {})),
      agree: results.filter((r) => r.digest === reference.digest).length,
      finalCards: reference.cards,
      // The windows that read at full speed; with AGORA_FANOUT_SLOW, the slow ones apart (t-5189).
      delayMs: histStats(delays.normal, delays.max.normal),
      // t-5298: with AGORA_FANOUT_LEGACY_HALF, the odd windows subscribed as legacy ones; `delayMs` is then the even, modern ones.
      ...(LEGACY_HALF ? { legacyHalf: { windows: results.filter((r) => r.half).length, delayMs: histStats(delays.legacy, delays.max.legacy), dropped: dropped.filter((r) => r.half).length, snapshotsPerWindow: +(results.filter((r) => r.half).reduce((a, r) => a + r.snapshots, 0) / Math.max(1, results.filter((r) => r.half).length)).toFixed(1) } } : {}),
      ...(SLOW ? { slow: { windows: SLOW, kibps: SLOW_KIBPS, dropped: dropped.filter((r) => r.slow).length, droppedOthers: dropped.filter((r) => !r.slow).length, delayMs: histStats(delays.slow, delays.max.slow) } } : {}),
      eventFrames: results.reduce((a, r) => a + r.frames, 0),
      // t-5189: what a window read off its socket per second of load, the full-speed ones and the slow ones apart.
      windowKiBps: Object.fromEntries(['normal', 'slow'].map((kind) => { const rs = results.filter((r) => (kind === 'slow') === !!r.slow); return [kind, rs.length ? +(rs.reduce((a, r) => a + r.bytes, 0) / rs.length / 1024 / (OFFERED / RATE)).toFixed(1) : null]; })),
      // t-5189: the whole-board snapshots the load brought (a legacy window gets one at most once a second).
      snapshots: { perWindowMean: +(results.reduce((a, r) => a + r.snapshots, 0) / Math.max(1, results.length)).toFixed(1), largestKiB: +(Math.max(0, ...results.map((r) => r.largestSnapshot)) / 1024).toFixed(1) },
      // Where the time went: the hub's threads (share of one core over the load), its write calls, and the sockets' queues.
      hubThreads: Object.entries(threads1)
        .map(([tid, t]) => [t.name, +((t.ticks - (threads0[tid]?.ticks ?? 0)) / 100 / loadSeconds).toFixed(2)])
        .filter(([, share]) => share >= 0.02)
        .sort((a, b) => b[1] - a[1]),
      ingest: { events: timings1.ingest_count - timings0.ingest_count, lockWaitMsMean: +(per('lock_wait') * 1000).toFixed(3), workMsMean: +(per('ingest') * 1000).toFixed(3), workSecondsTotal: +(timings1.ingest_sum - timings0.ingest_sum).toFixed(2) },
      ...(traced ? { trace: traced } : {}),
      hubWrites: io1.syscw - io0.syscw,
      hubBytesWritten: io1.wchar - io0.wchar,
      socketQueuesKiB: { hubSendMax: +(queues.hubSendMax / 1024).toFixed(1), readerRecvMax: +(queues.readerRecvMax / 1024).toFixed(1) },
      readerCoreShareMax: +Math.max(0, ...readers1.map((t, i) => (t - readers0[i]) / 100 / loadSeconds)).toFixed(2),
      load: { before: loadBefore, duringMax: Math.max(0, ...loads), duringMean: +(loads.reduce((a, b) => a + b, 0) / loads.length).toFixed(2) },
      otherCpusBusy: { before: +otherBusy(before).toFixed(3), during: +otherBusy(during).toFixed(3) },
      ...(SECONDS || process.env.AGORA_FANOUT_TIMELINE_S ? {
        timeline,
        catchUp: Object.entries(delays.buckets)
          .map(([bucket, b]) => ({ s: (Number(bucket) * TIMELINE_MS) / 1000, ...histStats(b.normal, null), ...(SLOW ? { slow: histStats(b.slow, null) } : {}) }))
          .sort((a, b) => a.s - b.s),
      } : {}),
    };
  } finally {
    stop();
    await sleep(300);
    if (!process.env.AGORA_FANOUT_KEEP) rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}

async function main() {
  const args = process.argv.slice(2);
  const arg = (name) => {
    const i = args.indexOf(name);
    return i < 0 ? undefined : args[i + 1];
  };
  const role = arg('--role');
  if (role) {
    const config = await new Promise((r) => process.once('message', r));
    try {
      await (role === 'producer' ? producer(config) : role === 'trace' ? trace(config) : readers(config));
    } catch (e) {
      console.error(`${role}: ${e.stack ?? e}`);
      process.exit(1);
    }
    process.exit(0);
  }
  const bin = resolve(arg('--bin') ?? join(root, 'target/release/agora'));
  // The orchestrator (and the `ss` it runs) stays off the cores it measures.
  execFileSync('taskset', ['-cp', process.env.AGORA_FANOUT_MAIN_CPUS ?? '14', String(process.pid)], { stdio: 'ignore' });
  const which = arg('--rows') ?? 'all';
  const numbers = which === 'all' ? ROWS.map((_, i) => i + 1) : which.split(',').map(Number);
  const out = [];
  for (const n of numbers) {
    const row = ROWS[n - 1];
    if (!row) throw new Error(`no row ${n}`);
    console.log(`row ${n}: ${row.nodes} node(s), ${row.cards} cards, ${row.mode} windows, ${row.intervalMs} ms batches`);
    const r = await runRow(bin, n, row);
    console.log(JSON.stringify(r));
    out.push(r);
    const json = arg('--json');
    if (json) writeFileSync(json, JSON.stringify(out, null, 2));
  }
}

main().catch((e) => {
  console.error(e.stack ?? e);
  process.exit(1);
});
