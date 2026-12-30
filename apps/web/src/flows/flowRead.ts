// t-6005 (ADR-0169, docs/specs/flows.md): the window's reading of a flow's TOML, so Set up a flow draws the steps from the exact bytes it
// signs. It is a line-by-line port of `agora_core::flow::parse`, which stays the authority: the writer and every node read the signed
// bytes again with it and refuse a flow whole. The two are held together by golden outputs the Rust tests write from the same fixture flows
// (`schema/fixtures/flows/`, flowRead.test.ts); a text this reading takes but the node refuses shows the node's code at enable (agent-224).
// Same order of checks as the Rust reading, so a flow with two faults is refused with the same code. Keys are visited in byte order, as
// the `toml` crate's table (a BTreeMap without `preserve_order`) holds them.
import { parse as parseToml } from 'smol-toml';
import type { Flow, FlowEdge, FlowStep } from './flow';

export const FORMAT = 1n;
export const MAX_BYTES = 64 * 1024;
export const MAX_STEPS = 64;
export const MAX_ARGV = 64;
export const MAX_TEXT = 1024;
export const DEFAULT_TIMEOUT_S = 600;
export const MAX_TIMEOUT_S = 3600;
export const MAX_LOOP = 10;
export const MAX_WAIT_S = 24 * 60 * 60;
export const MAX_ENV = 32;
const MAX_WORD = 4096;
const MAX_LABEL = 32;
const MAX_AFTER = 256;

export type FlowCode = 'too_large' | 'not_text' | 'not_toml' | 'format' | 'unknown_key' | 'missing' | 'invalid' | 'duplicate_id'
  | 'unknown_step' | 'unknown_slot' | 'edge' | 'branch' | 'unreachable';
/** A refused flow: why, and where. `at` is a step's id (empty for the document's own keys); `key` the key, or an edge's path. */
export interface FlowError { code: FlowCode; at: string; key: string }
export type FlowReading = { ok: true; flow: Flow } | { ok: false; error: FlowError };

class Refused extends Error {
  constructor(readonly error: FlowError) { super(error.code); }
}
const refuse = (code: FlowCode, at: string, key: string): never => { throw new Refused({ code, at, key }); };

type Value = unknown;
type Table = Record<string, Value>;
const enc = new TextEncoder();
const bytes = (s: string): number => enc.encode(s).length;
const isTable = (v: Value): v is Table => typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Date);
const isString = (v: Value): v is string => typeof v === 'string';
const isInt = (v: Value): v is bigint => typeof v === 'bigint';
const I64_MIN = -(1n << 63n);
const I64_MAX = (1n << 63n) - 1n;
/** Rust's toml refuses an integer outside signed 64-bit, wherever it appears; smol-toml gives a bigint. */
const integersInI64 = (v: Value): boolean => {
  if (isInt(v)) return v >= I64_MIN && v <= I64_MAX;
  if (Array.isArray(v)) return v.every(integersInI64);
  if (isTable(v)) return Object.values(v).every(integersInI64);
  return true;
};
/** The keys in byte order (Rust's `String` order), as the `toml` crate's table iterates them. */
const sortedKeys = (t: Table): string[] => Object.keys(t).sort((a, b) => {
  const x = enc.encode(a), y = enc.encode(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i]! - y[i]!;
  return x.length - y.length;
});
/** `char::is_control`: the Unicode Cc category. */
const hasControl = (s: string): boolean => /[\u0000-\u001f\u007f-\u009f]/.test(s);

/** A name as the format has it: 1 to 64 of `a-z 0-9 . _ -`, starting with a letter or digit. */
export function nameOk(name: string): boolean {
  return /^[a-z0-9][a-z0-9._-]{0,63}$/.test(name);
}

class Keys {
  constructor(readonly table: Table, readonly at: string) {}
  only(known: readonly string[]): void {
    const key = sortedKeys(this.table).find((k) => !known.includes(k));
    if (key !== undefined) refuse('unknown_key', this.at, key);
  }
  missing(key: string): never { return refuse('missing', this.at, key); }
  invalid(key: string): never { return refuse('invalid', this.at, key); }
  has(key: string): boolean { return Object.prototype.hasOwnProperty.call(this.table, key); }
  get(key: string): Value { return this.has(key) ? this.table[key] : undefined; }
  string(key: string): string | undefined {
    if (!this.has(key)) return undefined;
    const v = this.table[key];
    return isString(v) ? v : this.invalid(key);
  }
  /** A text of 1 to MAX_TEXT bytes. */
  text(key: string): string | undefined {
    const t = this.string(key);
    if (t !== undefined && (t === '' || bytes(t) > MAX_TEXT || t.includes('\0'))) this.invalid(key);
    return t;
  }
  array(key: string): Value[] | undefined {
    if (!this.has(key)) return undefined;
    const v = this.table[key];
    return Array.isArray(v) ? v : this.invalid(key);
  }
  /** An integer in min..=max. */
  number(key: string, min: number, max: number): number | undefined {
    if (!this.has(key)) return undefined;
    const v = this.table[key];
    return isInt(v) && v >= BigInt(min) && v <= BigInt(max) ? Number(v) : this.invalid(key);
  }
}

class EdgeReader {
  constructor(readonly ids: ReadonlyMap<string, number>, readonly at: string) {}
  needed(t: Table, key: string): FlowEdge {
    return this.optional(t, key) ?? refuse('missing', this.at, key);
  }
  optional(t: Table, key: string): FlowEdge | undefined {
    return Object.prototype.hasOwnProperty.call(t, key) ? this.edge(t[key], key, true) : undefined;
  }
  /** An edge: a step's id, or `{ to, note, tail, max, exhausted }` (`exhausted` itself an edge with neither `max` nor `exhausted`). */
  edge(v: Value, key: string, top: boolean): FlowEdge {
    const invalid = (): never => refuse('invalid', this.at, key);
    const target = (id: string): number => this.ids.get(id) ?? refuse('unknown_step', this.at, key);
    if (isString(v)) return { to: target(v) };
    if (!isTable(v)) return invalid();
    const known = top ? ['to', 'note', 'tail', 'max', 'exhausted'] : ['to', 'note', 'tail'];
    const unknown = sortedKeys(v).find((k) => !known.includes(k));
    if (unknown !== undefined) refuse('unknown_key', this.at, `${key}.${unknown}`);
    const has = (k: string) => Object.prototype.hasOwnProperty.call(v, k);
    const to = !has('to') ? refuse('missing', this.at, `${key}.to`) : isString(v.to) ? target(v.to) : invalid();
    let note: string | undefined;
    if (has('note')) {
      const n = v.note;
      if (isString(n) && n !== '' && bytes(n) <= MAX_TEXT && !n.includes('\0')) note = n; else invalid();
    }
    let tail = false;
    if (has('tail')) { if (typeof v.tail === 'boolean') tail = v.tail; else invalid(); }
    let max: number | undefined;
    if (has('max')) { const m = v.max; if (isInt(m) && m >= 1n && m <= BigInt(MAX_LOOP)) max = Number(m); else invalid(); }
    const exhausted = has('exhausted') ? this.edge(v.exhausted, `${key}.exhausted`, false) : undefined;
    return { to, ...(note !== undefined ? { note } : {}), ...(tail ? { tail } : {}), ...(max !== undefined ? { max } : {}), ...(exhausted ? { exhausted } : {}) };
  }
}

function argv(k: Keys): string[] {
  const raw = k.array('argv') ?? k.missing('argv');
  if (raw.length === 0 || raw.length > MAX_ARGV) k.invalid('argv');
  const out: string[] = [];
  for (const v of raw) {
    if (isString(v) && bytes(v) <= MAX_WORD && !v.includes('\0')) out.push(v); else k.invalid('argv');
  }
  if (out[0] === '') k.invalid('argv');
  return out;
}

function dir(k: Keys): string {
  const d = k.string('dir');
  if (d === undefined) return '.';
  const ok = d !== '' && bytes(d) <= MAX_WORD && !/[\\:\0]/.test(d) && !d.startsWith('/') && d.split('/').every((p) => p !== '' && p !== '..');
  return ok ? d : k.invalid('dir');
}

function env(k: Keys): [string, string][] {
  if (!k.has('env')) return [];
  const t = k.get('env');
  if (!isTable(t)) return k.invalid('env');
  const names = sortedKeys(t);
  if (names.length > MAX_ENV) k.invalid('env');
  const out: [string, string][] = [];
  for (const name of names) {
    const value = t[name];
    const nameOk = name !== '' && bytes(name) <= 128 && /^[A-Z_][A-Z0-9_]*$/.test(name) && !['PATH', 'HOME', 'SYSTEMROOT'].includes(name);
    if (isString(value) && nameOk && bytes(value) <= MAX_WORD && !value.includes('\0')) out.push([name, value]);
    else refuse('invalid', k.at, 'env');
  }
  return out;
}

function metric(k: Keys): { after: string; atLeast?: number; atMost?: number } | undefined {
  if (!k.has('metric')) return undefined;
  const t = k.get('metric');
  if (!isTable(t)) return k.invalid('metric');
  const bad = (): never => refuse('invalid', k.at, 'metric');
  const unknown = sortedKeys(t).find((key) => !['after', 'at_least', 'at_most'].includes(key));
  if (unknown !== undefined) refuse('unknown_key', k.at, `metric.${unknown}`);
  const has = (key: string) => Object.prototype.hasOwnProperty.call(t, key);
  const a = t.after;
  const after = has('after') && isString(a) && a !== '' && bytes(a) <= MAX_AFTER ? a : bad();
  const number = (v: Value): number | undefined => (isInt(v) ? Number(v) : typeof v === 'number' && Number.isFinite(v) ? v : undefined);
  if (has('at_least') && !has('at_most')) return { after, atLeast: number(t.at_least) ?? bad() };
  if (has('at_most') && !has('at_least')) return { after, atMost: number(t.at_most) ?? bad() };
  return bad();
}

function edgesOf(step: FlowStep): [string, FlowEdge][] {
  const top: [string, FlowEdge][] = [];
  switch (step.kind) {
    case 'take': case 'give': case 'move': case 'message': case 'check': top.push(['next', step.next]); break;
    case 'wait': top.push(['next', step.next]); if (step.givenBack) top.push(['given_back', step.givenBack]); if (step.timeout) top.push(['timeout', step.timeout]); break;
    case 'branch': top.push(['if_true', step.ifTrue], ['if_false', step.ifFalse]); break;
    case 'ask': top.push(['next', step.next]); if (step.returned) top.push(['returned', step.returned]); break;
  }
  const out: [string, FlowEdge][] = [];
  for (const [key, edge] of top) { out.push([key, edge]); if (edge.exhausted) out.push([`${key}.exhausted`, edge.exhausted]); }
  return out;
}

// Match flow_run::given_back_way even just after a give, before the next wait is visible.
export function takeBackRoute(flow: Flow, stepId: string): { index: number; edge: FlowEdge; keepsCard: boolean } | undefined {
  let index = flow.steps.findIndex((s) => s.id === stepId);
  for (let left = flow.steps.length; left > 0; left--) {
    const step = flow.steps[index];
    if (!step) return;
    if (step.kind === 'wait') {
      // A wait for the return itself follows next. A report wait can have a separate return edge.
      const edge = step.on === 'given_back' ? step.next : step.on === 'reported' ? step.givenBack : undefined;
      return edge && { index, edge, keepsCard: actsOnCard(flow, edge.to) };
    }
    if (step.kind !== 'give' && step.kind !== 'message' && step.kind !== 'move') return;
    index = step.next.to;
  }
}

// Same breadth-first decision as flow_run::next_decision. A Return can arrive before the Ask.
export function reviewReturnRoute(flow: Flow, stepId: string): { index: number; edge: FlowEdge } | undefined {
  const pending = new Set([flow.steps.findIndex((step) => step.id === stepId)]);
  for (const index of pending) {
    const step = flow.steps[index];
    if (!step || step.kind === 'take') continue;
    if ((step.kind === 'ask' && step.on === 'review') || (step.kind === 'wait' && step.on === 'review_decided')) {
      const edge = step.kind === 'ask' ? step.returned : step.next;
      return edge && actsOnCard(flow, edge.to) ? { index, edge } : undefined;
    }
    for (const [, edge] of edgesOf(step)) pending.add(edge.to);
  }
}

// A message alone leaves the card in the chosen column. A later take starts a different run.
function actsOnCard(flow: Flow, from: number): boolean {
  const pending = new Set([from]);
  for (const index of pending) {
    const step = flow.steps[index];
    if (!step || step.kind === 'take') continue;
    if (step.kind === 'give' || step.kind === 'move') return true;
    for (const [, edge] of edgesOf(step)) pending.add(edge.to);
  }
  return false;
}

function edgesOk(flow: Flow): void {
  const isTake = (to: number) => flow.steps[to]!.kind === 'take';
  const isBranch = (to: number) => flow.steps[to]!.kind === 'branch';
  flow.steps.forEach((step, i) => {
    const branch = step.kind === 'branch';
    for (const [key, edge] of edgesOf(step)) {
      const exhausted = key.endsWith('.exhausted');
      const back = edge.to <= i && !isTake(edge.to);
      if (back && exhausted) refuse('edge', step.id, key);
      if (!back && (edge.max !== undefined || edge.exhausted !== undefined)) refuse('edge', step.id, key);
      if (edge.tail && !branch) refuse('edge', step.id, key);
      const fromCheckNext = key === 'next' && step.kind === 'check';
      if (fromCheckNext !== isBranch(edge.to)) refuse('branch', step.id, key);
    }
  });
}

function reachable(flow: Flow): void {
  const seen = new Set([0]);
  const todo = [0];
  while (todo.length) {
    const i = todo.pop()!;
    for (const [, edge] of edgesOf(flow.steps[i]!)) if (!seen.has(edge.to)) { seen.add(edge.to); todo.push(edge.to); }
  }
  const lost = flow.steps.find((_, i) => !seen.has(i));
  if (lost) refuse('unreachable', lost.id, '');
}

/** Reads and checks a flow's bytes, as `agora_core::flow::parse` does. */
export function readFlow(input: Uint8Array): FlowReading {
  try {
    return { ok: true, flow: read(input) };
  } catch (e) {
    if (e instanceof Refused) return { ok: false, error: e.error };
    throw e;
  }
}

function read(input: Uint8Array): Flow {
  if (input.length > MAX_BYTES) refuse('too_large', '', '');
  let text: string;
  try { text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(input); } catch { return refuse('not_text', '', ''); }
  let doc: Table;
  try { doc = parseToml(text, { integersAsBigInt: true }) as Table; } catch { return refuse('not_toml', '', ''); }
  if (!integersInI64(doc)) return refuse('not_toml', '', '');
  const top = new Keys(doc, '');
  top.only(['format', 'name', 'slots', 'steps', 'at_once']);
  if (doc.format !== FORMAT) refuse('format', '', 'format');
  const name = top.string('name') ?? top.missing('name');
  if (!nameOk(name)) top.invalid('name');
  const atOnce = top.number('at_once', 1, 16) ?? 1;
  const slots: string[] = [];
  for (const v of top.array('slots') ?? []) {
    if (isString(v) && nameOk(v) && !slots.includes(v)) slots.push(v); else top.invalid('slots');
  }
  const raw = top.array('steps') ?? top.missing('steps');
  if (raw.length === 0 || raw.length > MAX_STEPS) top.invalid('steps');
  // The ids first, so an edge can name a later step.
  const ids = new Map<string, number>();
  const tables: [string, Table][] = [];
  raw.forEach((v, i) => {
    if (!isTable(v)) top.invalid('steps');
    const t = v as Table;
    const has = Object.prototype.hasOwnProperty.call(t, 'id');
    const idv = t.id;
    const id = !has ? refuse('missing', '', 'id') : isString(idv) && nameOk(idv) ? idv : refuse('invalid', '', 'id');
    if (ids.has(id)) refuse('duplicate_id', id, 'id');
    ids.set(id, i);
    tables.push([id, t]);
  });
  const steps: FlowStep[] = [];
  for (const [id, t] of tables) {
    const k = new Keys(t, id);
    const reader = new EdgeReader(ids, id);
    const kind = k.string('kind') ?? k.missing('kind');
    switch (kind) {
      case 'take': {
        k.only(['id', 'kind', 'column', 'label', 'next']);
        const c = k.string('column');
        const column = c === undefined || c === 'todo' ? 'todo' : c === 'blocked' ? 'blocked' : k.invalid('column');
        const label = k.string('label');
        if (label !== undefined && (label === '' || bytes(label) > MAX_LABEL || hasControl(label))) k.invalid('label');
        steps.push({ id, kind, column, ...(label !== undefined ? { label } : {}), next: reader.needed(t, 'next') });
        break;
      }
      case 'give': {
        k.only(['id', 'kind', 'slot', 'next']);
        const slot = k.string('slot') ?? k.missing('slot');
        if (!slots.includes(slot)) refuse('unknown_slot', id, 'slot');
        steps.push({ id, kind, slot, next: reader.needed(t, 'next') });
        break;
      }
      case 'wait': {
        k.only(['id', 'kind', 'for', 'seconds', 'next', 'given_back', 'timeout']);
        const f = k.string('for');
        const on = f === 'reported' || f === 'given_back' || f === 'review_decided' ? f : f !== undefined ? k.invalid('for') : k.missing('for');
        const seconds = k.number('seconds', 1, MAX_WAIT_S);
        const givenBack = reader.optional(t, 'given_back');
        if (givenBack && on !== 'reported') k.invalid('given_back');
        const timeout = reader.optional(t, 'timeout');
        if (seconds !== undefined && !timeout) k.missing('timeout');
        if (seconds === undefined && timeout) k.missing('seconds');
        steps.push({ id, kind, on, ...(seconds !== undefined ? { seconds } : {}), next: reader.needed(t, 'next'), ...(givenBack ? { givenBack } : {}), ...(timeout ? { timeout } : {}) });
        break;
      }
      case 'check': {
        k.only(['id', 'kind', 'argv', 'dir', 'timeout_s', 'env', 'metric', 'next']);
        const a = argv(k);
        const d = dir(k);
        const timeoutS = k.number('timeout_s', 1, MAX_TIMEOUT_S) ?? DEFAULT_TIMEOUT_S;
        const e = env(k);
        const m = metric(k);
        steps.push({ id, kind, argv: a, dir: d, timeoutS, env: e, ...(m ? { metric: m } : {}), next: reader.needed(t, 'next') });
        break;
      }
      case 'branch': {
        k.only(['id', 'kind', 'if_true', 'if_false']);
        const ifTrue = reader.needed(t, 'if_true');
        steps.push({ id, kind, ifTrue, ifFalse: reader.needed(t, 'if_false') });
        break;
      }
      case 'move': {
        k.only(['id', 'kind', 'column', 'next']);
        const c = k.string('column');
        const column = c === 'todo' || c === 'doing' || c === 'blocked' ? c : c !== undefined ? k.invalid('column') : k.missing('column');
        steps.push({ id, kind, column, next: reader.needed(t, 'next') });
        break;
      }
      case 'message': {
        k.only(['id', 'kind', 'to', 'text', 'next']);
        const to0 = k.string('to');
        const to = to0 === 'leader' ? { leader: true as const } : to0 === 'person' ? { person: true as const }
          : to0 !== undefined && slots.includes(to0) ? { slot: to0 } : to0 !== undefined ? refuse('unknown_slot', id, 'to') : k.missing('to');
        const text = k.text('text') ?? k.missing('text');
        steps.push({ id, kind, to, text, next: reader.needed(t, 'next') });
        break;
      }
      case 'ask': {
        k.only(['id', 'kind', 'for', 'text', 'next', 'returned']);
        const f = k.string('for');
        const on = f === 'review' || f === 'go_on' ? f : f !== undefined ? k.invalid('for') : k.missing('for');
        const text = k.text('text');
        if (on === 'go_on' && text === undefined) k.missing('text');
        if (on === 'review' && text !== undefined) k.invalid('text');
        const next = reader.needed(t, 'next');
        const returned = reader.optional(t, 'returned');
        steps.push({ id, kind, on, ...(text !== undefined ? { text } : {}), next, ...(returned ? { returned } : {}) });
        break;
      }
      default:
        k.invalid('kind');
    }
  }
  const flow: Flow = { name, slots, steps, ...(atOnce > 1 ? { atOnce } : {}) };
  edgesOk(flow);
  reachable(flow);
  return flow;
}

/** A reading as the golden outputs write it (`schema/fixtures/flows/*.json`): the Rust tests write them, this reading must equal them. */
export function goldenOf(reading: FlowReading): unknown {
  if (!reading.ok) return { err: reading.error };
  const edge = (e: FlowEdge | undefined): unknown => e === undefined ? null
    : { to: e.to, note: e.note ?? null, tail: !!e.tail, max: e.max ?? null, exhausted: edge(e.exhausted) };
  const step = (s: FlowStep): unknown => {
    switch (s.kind) {
      case 'take': return { id: s.id, kind: s.kind, column: s.column, label: s.label ?? null, next: edge(s.next) };
      case 'give': return { id: s.id, kind: s.kind, slot: s.slot, next: edge(s.next) };
      case 'wait': return { id: s.id, kind: s.kind, for: s.on, seconds: s.seconds ?? null, next: edge(s.next), given_back: edge(s.givenBack), timeout: edge(s.timeout) };
      case 'check': return { id: s.id, kind: s.kind, argv: s.argv, dir: s.dir, timeout_s: s.timeoutS, env: s.env,
        metric: s.metric ? { after: s.metric.after, ...(s.metric.atLeast !== undefined ? { at_least: s.metric.atLeast } : { at_most: s.metric.atMost }) } : null, next: edge(s.next) };
      case 'branch': return { id: s.id, kind: s.kind, if_true: edge(s.ifTrue), if_false: edge(s.ifFalse) };
      case 'move': return { id: s.id, kind: s.kind, column: s.column, next: edge(s.next) };
      case 'message': return { id: s.id, kind: s.kind, to: 'leader' in s.to ? 'leader' : 'person' in s.to ? 'person' : { slot: s.to.slot }, text: s.text, next: edge(s.next) };
      case 'ask': return { id: s.id, kind: s.kind, for: s.on, text: s.text ?? null, next: edge(s.next), returned: edge(s.returned) };
    }
  };
  return { ok: { name: reading.flow.name, slots: reading.flow.slots, steps: reading.flow.steps.map(step) } };
}
