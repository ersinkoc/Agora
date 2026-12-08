// t-4362 (a) (the round 3 close audit's gap 7, t-4271's follow-up): an edit request drawn as the lines it removes and adds, as Needs
// you's frame draws it. Read from the request's own input only (the detail, which is what the decision is signed over), never from the
// agent's workspace: that is what the agent already changed, not what it asks. Every key of the input must be accounted for by one known
// shape: one replacement (with or without `replace_all`), several (`edits`), or a whole file (`content`). Anything else (a key it does not
// know, two names for one side, a key named twice, an input the machine cut, a patch text, more than EDIT_LINE_LIMIT lines) draws nothing, and the card
// shows the input as it came, so nothing beside Allow says less than the request. Pure: never throws. The text is kept as it came; the
// view draws every line through `visible`.

export type EditLineKind = 'ctx' | 'del' | 'add';
export interface EditLine { kind: EditLineKind; text: string }
// One replacement (or the whole file). `every`: it changes every place the old text occurs, not the first.
export interface EditPart { lines: EditLine[]; every: boolean }
export interface EditDiff { path: string; parts: EditPart[]; added: number; removed: number; whole: boolean }

// More lines than a request card can hold to read before Allow: the input as it came instead (the full request, open).
export const EDIT_LINE_LIMIT = 400;

const PATH = ['file_path', 'filePath', 'path'];
const OLD = ['old_string', 'oldText', 'old_str'];
const NEW = ['new_string', 'newText', 'new_str'];
const EVERY = ['replace_all', 'replaceAll'];

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

// The one key of `names` the input holds: undefined when it holds none, null when it holds two (which one is meant is not ours to guess).
function one(o: Record<string, unknown>, names: string[], used: Set<string>): [string, unknown] | undefined | null {
  const found = names.filter((n) => Object.hasOwn(o, n));
  if (found.length > 1) return null;
  const key = found[0];
  if (key === undefined) return undefined;
  used.add(key);
  return [key, o[key]];
}

// Whether any object of valid JSON text names a key twice (agent-191's review): JSON.parse keeps the last, and the tool's own parser may
// keep the first, so what is drawn could be another edit than the one that runs. Keys are compared decoded ("new\u005fstring" is
// "new_string"). Only for text JSON.parse already read, so every string ends.
function keyTwice(s: string): boolean {
  const stack: ({ keys: Set<string>; key: boolean } | null)[] = []; // an object's keys, or null for an array
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    const top = stack[stack.length - 1];
    if (c === '"') {
      let j = i + 1;
      while (j < s.length && s[j] !== '"') j += s[j] === '\\' ? 2 : 1;
      if (top?.key) {
        const name = JSON.parse(s.slice(i, j + 1)) as string;
        if (top.keys.has(name)) return true;
        top.keys.add(name);
        top.key = false;
      }
      i = j;
    } else if (c === '{') stack.push({ keys: new Set(), key: true });
    else if (c === '[') stack.push(null);
    else if (c === '}' || c === ']') stack.pop();
    else if (c === ',' && top) top.key = true;
  }
  return false;
}

const lines = (text: string): string[] => {
  if (text === '') return [];
  const out = text.split('\n');
  if (out[out.length - 1] === '') out.pop();
  return out;
};

// The lines both sides share at the start and the end are context; the rest of the old side is removed and of the new side added.
function part(old: string, now: string, every: boolean): EditPart {
  const a = lines(old);
  const b = lines(now);
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const ctx = (l: string): EditLine => ({ kind: 'ctx', text: l });
  return {
    every,
    lines: [
      ...a.slice(0, head).map(ctx),
      ...a.slice(head, a.length - tail).map((l): EditLine => ({ kind: 'del', text: l })),
      ...b.slice(head, b.length - tail).map((l): EditLine => ({ kind: 'add', text: l })),
      ...a.slice(a.length - tail).map(ctx),
    ],
  };
}

// One replacement: its old and new text, and `replace_all` if it says so; every other key of `o` (but `allowed`) makes it unknown.
function replacement(o: Record<string, unknown>, allowed: Set<string>): EditPart | undefined {
  const used = new Set(allowed);
  const old = one(o, OLD, used);
  const now = one(o, NEW, used);
  const every = one(o, EVERY, used);
  if (!old || !now || every === null) return undefined;
  if (typeof old[1] !== 'string' || typeof now[1] !== 'string') return undefined;
  if (every && typeof every[1] !== 'boolean') return undefined;
  if (Object.keys(o).some((k) => !used.has(k))) return undefined;
  return part(old[1], now[1], every?.[1] === true);
}

export function editDiff(detail: string): EditDiff | undefined {
  const s = detail.trim();
  // The machine ends an input it cut with "…": what is left is not the request (and is not JSON either).
  if (!s.startsWith('{') || s.endsWith('…')) return undefined;
  let o: unknown;
  try { o = JSON.parse(s); } catch { return undefined; }
  if (!isObject(o) || keyTwice(s)) return undefined;
  const used = new Set<string>();
  const path = one(o, PATH, used);
  if (!path || typeof path[1] !== 'string' || path[1] === '') return undefined;
  let parts: EditPart[];
  let whole = false;
  if (Object.hasOwn(o, 'edits')) {
    const edits = o.edits;
    if (Object.keys(o).length !== 2 || !Array.isArray(edits) || edits.length === 0) return undefined;
    const drawn = edits.map((e) => (isObject(e) ? replacement(e, new Set()) : undefined));
    if (drawn.some((p) => p === undefined)) return undefined;
    parts = drawn as EditPart[];
  } else if (Object.hasOwn(o, 'content')) {
    if (Object.keys(o).length !== 2 || typeof o.content !== 'string') return undefined;
    parts = [part('', o.content, false)];
    whole = true;
  } else {
    const p = replacement(o, used);
    if (!p) return undefined;
    parts = [p];
  }
  let added = 0;
  let removed = 0;
  let total = 0;
  for (const p of parts) for (const l of p.lines) {
    total++;
    if (l.kind === 'add') added++;
    else if (l.kind === 'del') removed++;
  }
  if (total > EDIT_LINE_LIMIT) return undefined;
  return { path: path[1], parts, added, removed, whole };
}
