// t-6175 (ADR-0169 phase (b)): what the visual editor does to a flow. Each operation takes a flow and gives a new one, written back as TOML
// (`writeFlow`) and read again (`readFlow`): an edit the format refuses gives the reading's refusal (its code, step and key), so the editor
// snaps back with the same reason Edit as text shows. Where a step stands is only its place in the order (nothing else is stored), so a move
// that would turn a forward edge into a loop, or a loop into a forward edge, is refused (`edge`): moving a step never changes what a flow
// does. Pure: no I/O.
import type { Flow, FlowEdge, FlowStep } from './flow';
import { DEFAULT_TIMEOUT_S, MAX_BYTES, readFlow, type FlowError } from './flowRead';
import { writeFlow } from './flowWrite';

/** An edge of a step: `next`, a branch's two ways, a wait's or ask's other ways, or the way out of one of those loops. */
export type EdgeKey = 'next' | 'if_true' | 'if_false' | 'given_back' | 'timeout' | 'returned';
export type EdgePath = EdgeKey | `${EdgeKey}.exhausted`;

export type Edited = { ok: true; flow: Flow; text: string } | { ok: false; error: FlowError };

const enc = new TextEncoder();

/** A valid compact document may exceed the byte limit in the visual editor's canonical form. */
export function needsTextEdit(flow: Flow): boolean {
  return enc.encode(writeFlow(flow)).length > MAX_BYTES;
}

/** Writes `flow` and reads it again: the edited flow as the node will read it, or why it would be refused. */
export function settle(flow: Flow): Edited {
  const text = writeFlow(flow);
  const read = readFlow(enc.encode(text));
  return read.ok ? { ok: true, flow: read.flow, text } : { ok: false, error: read.error };
}

const FIELD: Record<EdgeKey, string> = {
  next: 'next', if_true: 'ifTrue', if_false: 'ifFalse', given_back: 'givenBack', timeout: 'timeout', returned: 'returned',
};

/** The keys of the edges `step` can have, in the format's order (optional ones included). */
export function edgeKeysOf(step: FlowStep): EdgeKey[] {
  switch (step.kind) {
    case 'branch': return ['if_true', 'if_false'];
    case 'wait': return ['next', 'given_back', 'timeout'];
    case 'ask': return ['next', 'returned'];
    default: return ['next'];
  }
}

/** The edge at `path` of `step`, if it has one. */
export function edgeAt(step: FlowStep, path: EdgePath): FlowEdge | undefined {
  const [key, sub] = path.split('.') as [EdgeKey, string | undefined];
  if (!edgeKeysOf(step).includes(key)) return undefined;
  const top = (step as unknown as Record<string, FlowEdge | undefined>)[FIELD[key]];
  return sub === undefined ? top : top?.exhausted;
}

/** `step` with the edge at `path` replaced (`undefined` removes an optional one; a required one cannot be removed: `missing`). */
function withEdge(step: FlowStep, path: EdgePath, edge: FlowEdge | undefined): FlowStep {
  const [key, sub] = path.split('.') as [EdgeKey, string | undefined];
  const field = FIELD[key];
  const fields = { ...(step as unknown as Record<string, unknown>) };
  if (sub === undefined) {
    if (edge === undefined) delete fields[field];
    else fields[field] = edge;
  } else {
    const top = fields[field] as FlowEdge | undefined;
    if (!top) return step;
    const { exhausted: _gone, ...rest } = top;
    fields[field] = edge === undefined ? rest : { ...rest, exhausted: edge };
  }
  return fields as unknown as FlowStep;
}

/** Every edge of `step` with `f` applied to its target (an `exhausted` edge too). */
function mapTargets(step: FlowStep, f: (to: number) => number): FlowStep {
  let out = step;
  for (const key of edgeKeysOf(step)) {
    const e = edgeAt(step, key);
    if (!e) continue;
    const moved: FlowEdge = { ...e, to: f(e.to), ...(e.exhausted ? { exhausted: { ...e.exhausted, to: f(e.exhausted.to) } } : {}) };
    out = withEdge(out, key, moved);
  }
  return out;
}

/** Every edge of the flow as (step index, path, edge). */
function edges(flow: Flow): [number, EdgePath, FlowEdge][] {
  const out: [number, EdgePath, FlowEdge][] = [];
  flow.steps.forEach((step, i) => {
    for (const key of edgeKeysOf(step)) {
      const e = edgeAt(step, key);
      if (!e) continue;
      out.push([i, key, e]);
      if (e.exhausted) out.push([i, `${key}.exhausted`, e.exhausted]);
    }
  });
  return out;
}

const isBack = (flow: Flow, from: number, to: number): boolean => to <= from && flow.steps[to]?.kind !== 'take';

/** Moves the step at `from` to place `to` in the order. Refused (`edge`) when that would turn a forward edge into a loop or back. */
export function moveStep(flow: Flow, from: number, to: number): Edited {
  const n = flow.steps.length;
  if (from < 0 || from >= n || to < 0 || to >= n) return settle(flow);
  // Old index → new index.
  const order = flow.steps.map((_, i) => i);
  order.splice(to, 0, ...order.splice(from, 1));
  const place = new Map(order.map((old, now) => [old, now]));
  const at = (old: number) => place.get(old)!;
  const steps = order.map((old) => mapTargets(flow.steps[old]!, at));
  const moved: Flow = { ...flow, steps };
  for (const [i, path, e] of edges(flow)) {
    if (isBack(flow, i, e.to) !== isBack(moved, at(i), at(e.to))) {
      return { ok: false, error: { code: 'edge', at: flow.steps[i]!.id, key: path } };
    }
  }
  return settle(moved);
}

/** Points the edge at `path` of step `from` at step `to`, keeping its note. A loop's cap and way out go when it stops being a loop, and an
 *  output tail goes when it does not leave a branch. `to` undefined removes an optional edge. */
export function connect(flow: Flow, from: number, path: EdgePath, to: number | undefined): Edited {
  const step = flow.steps[from];
  if (!step) return settle(flow);
  if (to === undefined) {
    // `next` and a branch's two ways are needed: removing one is refused as the reading refuses a step without it.
    if (path === 'next' || path === 'if_true' || path === 'if_false') return { ok: false, error: { code: 'missing', at: step.id, key: path } };
    return replace(flow, from, withEdge(step, path, undefined));
  }
  const old = edgeAt(step, path);
  let edge: FlowEdge = { ...(old ?? {}), to };
  if (!path.endsWith('.exhausted') && !isBack(flow, from, to)) {
    const { max: _m, exhausted: _x, ...rest } = edge;
    edge = rest;
  }
  if (step.kind !== 'branch') {
    const { tail: _t, ...rest } = edge;
    edge = rest;
  }
  return replace(flow, from, withEdge(step, path, edge));
}

/** Sets an edge's note, output tail or loop cap (`undefined` removes it: the cap is then the default). */
export function setEdge(flow: Flow, from: number, path: EdgePath, patch: { note?: string | undefined; tail?: boolean; max?: number | undefined }): Edited {
  const step = flow.steps[from];
  const old = step && edgeAt(step, path);
  if (!step || !old) return settle(flow);
  const edge: Record<string, unknown> = { ...old };
  for (const [k, v] of Object.entries(patch)) {
    if (v === undefined || v === false) delete edge[k];
    else edge[k] = v;
  }
  return replace(flow, from, withEdge(step, path, edge as unknown as FlowEdge));
}

/** A step's fields that may be left out, and what the reading fills in for the ones it gives a default. */
const OPTIONAL = new Set(['label', 'seconds', 'metric', 'text']);
const DEFAULTS: Record<string, unknown> = { dir: '.', timeoutS: DEFAULT_TIMEOUT_S, env: [] };
/** A field's key in the format. */
const KEY: Record<string, string> = { on: 'for', timeoutS: 'timeout_s' };

/** Replaces a step's own fields (its id too: edges name steps by place, so they follow); its kind and edges stay. `undefined` clears a
 *  field: an optional one goes, one with a default gets it, and a needed one is refused (`missing`), as the reading would. */
export function setStep(flow: Flow, at: number, patch: Partial<FlowStep>): Edited {
  const step = flow.steps[at];
  if (!step) return settle(flow);
  const next = { ...step } as Record<string, unknown>;
  for (const [k, v] of Object.entries(patch)) {
    if (k === 'kind' || Object.values(FIELD).includes(k)) continue;
    if (v !== undefined) next[k] = v;
    else if (k in DEFAULTS) next[k] = DEFAULTS[k];
    else if (OPTIONAL.has(k) && !(k === 'text' && step.kind === 'message')) delete next[k];
    else return { ok: false, error: { code: 'missing', at: step.id, key: KEY[k] ?? k } };
  }
  return replace(flow, at, next as unknown as FlowStep);
}

/** The flow's role slots, replaced. */
export function setSlots(flow: Flow, slots: string[]): Edited {
  return settle({ ...flow, slots });
}

/** A new step's own fields: a step without its id and edges (`insert` gives those). */
export type NewStep = { [K in FlowStep['kind']]: Omit<Extract<FlowStep, { kind: K }>, 'id' | 'next' | 'ifTrue' | 'ifFalse' | 'givenBack' | 'timeout' | 'returned'> }[FlowStep['kind']];

/** A free id for a new step of `kind`: the kind itself, else with `-2`, `-3`, … */
export function freeId(flow: Flow, kind: string): string {
  const ids = new Set(flow.steps.map((s) => s.id));
  if (!ids.has(kind)) return kind;
  for (let n = 2; ; n++) if (!ids.has(`${kind}-${n}`)) return `${kind}-${n}`;
}

/** Puts a new step on the edge at `path` of step `from`, right after it in the order: `from` goes to the new step, and the new step goes
 *  where the edge went, keeping that edge's note, cap and way out (a branch's two ways both go there; its output tail only from a branch).
 *  A new check comes with the branch that reads it, as the format asks (`branch`). */
export function insert(flow: Flow, from: number, path: EdgeKey, fields: NewStep): Edited {
  const step = flow.steps[from];
  const old = step && edgeAt(step, path);
  if (!step || !old) return settle(flow);
  const shift = (to: number) => (to > from ? to + (fields.kind === 'check' ? 2 : 1) : to);
  const steps = flow.steps.map((s) => mapTargets(s, shift));
  const carried: FlowEdge = { ...old, to: shift(old.to), ...(old.exhausted ? { exhausted: { ...old.exhausted, to: shift(old.exhausted.to) } } : {}) };
  // The check's output goes after a note only on an edge that leaves a branch.
  const { tail: _tail, ...untailed } = carried;
  const onward = fields.kind === 'check' || fields.kind === 'branch' ? carried : untailed;
  const id = freeId(flow, fields.kind);
  const added: FlowStep[] = [];
  if (fields.kind === 'check') {
    const branchId = freeId({ ...flow, steps: [...flow.steps, { id } as FlowStep] }, 'branch');
    added.push({ ...fields, id, next: { to: from + 2 } } as FlowStep);
    added.push({ id: branchId, kind: 'branch', ifTrue: onward, ifFalse: { to: onward.to } });
  } else if (fields.kind === 'branch') {
    added.push({ ...fields, id, ifTrue: onward, ifFalse: { to: onward.to } } as FlowStep);
  } else {
    added.push({ ...fields, id, next: onward } as FlowStep);
  }
  steps[from] = withEdge(steps[from]!, path, { to: from + 1 });
  steps.splice(from + 1, 0, ...added);
  return settle({ ...flow, steps });
}

/** Removes the step at `at`: every edge that went to it goes where it went (its `next`, or a branch's first way). The first step, where a
 *  run starts, is removed only when another is left to start from. */
export function remove(flow: Flow, at: number): Edited {
  const step = flow.steps[at];
  if (!step || flow.steps.length === 1) return settle(flow);
  const onward = (step.kind === 'branch' ? step.ifTrue : step.next).to;
  // A step that goes to itself leaves nothing to go on to: its edges go to the step after it.
  const target = onward === at ? (at + 1) % flow.steps.length : onward;
  const after = (to: number) => (to === at ? target : to);
  const shift = (to: number) => (to > at ? to - 1 : to);
  const rawSteps = flow.steps.filter((_, i) => i !== at).map((s) => mapTargets(mapTargets(s, after), shift));
  const nextFlow: Flow = { ...flow, steps: rawSteps };
  const steps = rawSteps.map((s, i) => {
    let out = s;
    for (const key of edgeKeysOf(s)) {
      const e = edgeAt(out, key);
      if (!e || isBack(nextFlow, i, e.to)) continue;
      if (e.max !== undefined || e.exhausted !== undefined) {
        const { max: _m, exhausted: _x, ...rest } = e;
        out = withEdge(out, key, rest);
      }
    }
    return out;
  });
  return settle({ ...flow, steps });
}

function replace(flow: Flow, at: number, step: FlowStep): Edited {
  const steps = flow.steps.slice();
  steps[at] = step;
  return settle({ ...flow, steps });
}
