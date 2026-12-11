// Frame envelope (docs/specs/protocol.md, crates/agora-protocol/src/frame.rs). One frame per WebSocket binary message:
//   stream_id varint, kind u8, flags u8 (bit 0 = seq), seq varint?, len varint, payload.

export const STREAM_CONTROL = 0;
export const STREAM_COMMANDS = 1;
export const STREAM_EVENTS = 2;

// Kind that ends a dynamic stream (a relayed terminal), from either side (ADR-0029).
export const STREAM_CLOSE = 255;

// Kinds on the control stream that a window uses: the hub's first frame, naming the person's role (ADR-0106), and an application ping,
// answered by the hub with a pong (protocol section 1).
// RELAY_CREDIT (ADR-0139): window to hub, an encoded `RelayCredit` (the window read that many more relayed payload bytes).
export const CONTROL_KIND = { WELCOME: 1, PING: 5, PONG: 6, RELAY_CREDIT: 7 } as const;

// ADR-0026 frame kinds on the events stream; ADR-0065: the pairing notices an owner's window gets (memory only, never an event).
export const EVENT_KIND = { EVENT: 0, EVENT_ACK: 1, SUBSCRIBE: 2, SNAPSHOT: 3, POSITIONED_EVENT: 4, PAIR_REQUESTED: 5, PAIR_DECIDED: 6, AGENT_ACTIVITY: 7,
  // ADR-0166: a running updater's output line, sent to the owner's windows only (memory only, never an event).
  AGENT_SELF_UPDATE_OUTPUT: 8,
  // ADR-0171: a clone's progress line, sent to the window session that started it only (memory only, never an event).
  REPO_CLONE_PROGRESS: 9 } as const;

export interface Frame {
  streamId: number;
  kind: number;
  seq?: number;
  payload: Uint8Array;
}

export const MAX_PAYLOAD = 1 << 20;

function putVarint(out: number[], v: number): void {
  let n = v;
  while (n >= 0x80) {
    out.push((n % 0x80) | 0x80);
    n = Math.floor(n / 0x80);
  }
  out.push(n);
}

export function encodeFrame(f: Frame): Uint8Array {
  if (f.payload.byteLength > MAX_PAYLOAD) throw new RangeError('payload too large');
  if (!Number.isInteger(f.streamId) || f.streamId < 0 || f.streamId > 0xffffffff) throw new RangeError('stream id out of range');
  if (!Number.isInteger(f.kind) || f.kind < 0 || f.kind > 0xff) throw new RangeError('kind out of range');
  if (f.seq !== undefined && (!Number.isSafeInteger(f.seq) || f.seq < 0)) throw new RangeError('sequence out of range');
  const head: number[] = [];
  putVarint(head, f.streamId);
  head.push(f.kind, f.seq === undefined ? 0 : 1);
  if (f.seq !== undefined) putVarint(head, f.seq);
  putVarint(head, f.payload.byteLength);
  const out = new Uint8Array(head.length + f.payload.byteLength);
  out.set(head, 0);
  out.set(f.payload, head.length);
  return out;
}

// Reads a canonical varint that fits in 2^53 (sequence numbers and lengths never get near that). `undefined` for
// anything malformed or truncated: a bad frame closes the connection, it never throws into the UI.
function getVarint(buf: Uint8Array, at: { pos: number }): number | undefined {
  let value = 0;
  for (let i = 0; i < 8; i++) {
    const b = buf[at.pos + i];
    if (b === undefined) return undefined;
    value += (b & 0x7f) * 2 ** (7 * i);
    if ((b & 0x80) === 0) {
      if (i > 0 && b === 0) return undefined; // padded, not canonical
      if (!Number.isSafeInteger(value)) return undefined;
      at.pos += i + 1;
      return value;
    }
  }
  return undefined;
}

export function decodeFrame(buf: Uint8Array): Frame | undefined {
  const at = { pos: 0 };
  const streamId = getVarint(buf, at);
  if (streamId === undefined || streamId > 0xffffffff) return undefined;
  const kind = buf[at.pos];
  const flags = buf[at.pos + 1];
  if (kind === undefined || flags === undefined || (flags & ~1) !== 0) return undefined;
  at.pos += 2;
  let seq: number | undefined;
  if (flags & 1) {
    seq = getVarint(buf, at);
    if (seq === undefined) return undefined;
  }
  const len = getVarint(buf, at);
  if (len === undefined || len > MAX_PAYLOAD || at.pos + len !== buf.byteLength) return undefined;
  return { streamId, kind, seq, payload: buf.subarray(at.pos, at.pos + len) };
}
