// A tool call in a conversation, in words. The node sends `{"tool": <title>, "arguments": <the agent's raw input>}` (ADR-0038);
// the title and the arguments were written by the agent, so they are shown as text. Pure: never throws, and anything it cannot
// read falls back to the text as it came.

// What kind of thing the agent did. `other` when nothing says.
export type ToolAction = 'read' | 'edit' | 'run' | 'search' | 'fetch' | 'delete' | 'move' | 'think' | 'other';

export interface ToolView {
  action: ToolAction;
  // The agent's own title ("Read src/auth.rs", "`cargo test`"); empty when the agent gave none worth showing.
  title: string;
  // The one argument a person wants to see first: the command, the file, the search, the address.
  subject: string;
  // Whether the subject is the first line of code the call ran (a `code` argument), not a command.
  code: boolean;
  // The tool's own name when the agent sent only that (`Bash`, `exec_command`, `apply_patch`): not a title, so the row says what the
  // call did in the window's own words and the name is shown with the arguments. Empty otherwise.
  name: string;
  // Every argument as name and text, for a folded "details" part. Empty when there were none.
  details: [string, string][];
  // What came, unchanged, when it could not be read as a tool call at all.
  raw: string;
}

// Titles an agent sends when it has no better one: the ACP tool kinds, and the bridge's own fallback.
const KINDS: Record<string, ToolAction> = {
  read: 'read', edit: 'edit', delete: 'delete', move: 'move', search: 'search', execute: 'run', think: 'think', fetch: 'fetch',
  other: 'other', tool: 'other',
};
// The argument that says what a call is about, in the order they are looked for, and what each one suggests the call does.
// A search names the folder it looks in too, so what it looks for comes before any path.
const SUBJECTS: [string, ToolAction][] = [
  ['command', 'run'], ['cmd', 'run'], ['pattern', 'search'], ['query', 'search'], ['url', 'fetch'], ['uri', 'fetch'],
  ['file_path', 'read'], ['filePath', 'read'], ['notebook_path', 'read'], ['path', 'read'], ['abs_path', 'read'], ['code', 'run'],
  ['description', 'other'],
];
const EDIT_KEYS = ['old_string', 'new_string', 'oldText', 'newText', 'content', 'edits', 'patch', 'diff', 'new_str', 'old_str'];
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

// A value as one would read it: text as it is, a command given as words joined, anything else as indented JSON.
function asText(v: unknown): string {
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  if (Array.isArray(v) && v.every((x) => typeof x === 'string')) {
    // `["bash", "-lc", "cargo test"]`: the shell is noise, the script is the command. A shell at another place
    // (`/tmp/x/bash`) is not: it is shown.
    if (v.length === 3 && /^((\/usr(\/local)?)?\/bin\/)?(ba|z|da)?sh$|^(pwsh|powershell|cmd)(\.exe)?$/i.test(v[0] as string) && /^(-l?c|\/c|-Command)$/i.test(v[1] as string)) return v[2] as string;
    return v.join(' ');
  }
  try { return JSON.stringify(v, null, 2) ?? ''; } catch { return ''; }
}

// The first string a key holds in text that is not quite JSON (cut short, or an adapter's own format).
function stringField(text: string, key: string): string | undefined {
  const m = new RegExp(`"${key}"\\s*:\\s*("(?:[^"\\\\]|\\\\.)*")`).exec(text);
  if (!m) return undefined;
  try { return JSON.parse(m[1] as string) as string; } catch { return undefined; }
}

// `whole`: an approval's ask, which is decided on, keeps every line of it (F2081); a row in a conversation shows the first.
function pickSubject(args: Record<string, unknown>, whole = false): { subject: string; hint: ToolAction; key: string } {
  for (const [key, hint] of SUBJECTS) {
    const v = args[key];
    if (v === undefined || v === null || v === '') continue;
    const s = asText(v);
    if (s && !s.includes('\n')) return { subject: s, hint, key };
    if (s && key !== 'description') return { subject: whole ? s : s.split('\n')[0] as string, hint, key };
  }
  return { subject: '', hint: 'other', key: '' };
}

function infer(keys: string[], hint: ToolAction): ToolAction {
  if (hint === 'run' || hint === 'search' || hint === 'fetch') return hint;
  if (keys.some((k) => EDIT_KEYS.includes(k))) return 'edit';
  return hint === 'read' ? 'read' : 'other';
}

// A tool's bare name: one word of letters, digits, `_` and `-` (`Bash`, `exec_command`, `codebase-search`).
const BARE_NAME = /^[A-Za-z_][A-Za-z0-9_-]*$/;

// The bridge's fallback title is the ACP kind or `tool`: a word for the window to say, not a title. A bare name is the tool's name,
// not a title either: the row says what the call did, and the name goes with the arguments. A title says more ("Read store.ts").
function titled(tool: string): { title: string; name: string; kind?: ToolAction } {
  const name = tool.trim();
  const key = name.toLowerCase();
  // The title is the agent's own words, so it is untrusted: only an own property of the table is a kind.
  // A name that happens to be an `Object.prototype` member (`constructor`, `__proto__`) is a name, not a kind.
  const kind = Object.hasOwn(KINDS, key) ? KINDS[key] : undefined;
  if (kind) return { title: '', name: '', kind };
  return BARE_NAME.test(name) ? { title: '', name } : { title: name, name: '' };
}

export function toolView(text: string): ToolView {
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch { parsed = undefined; }
  if (isObject(parsed) && typeof parsed.tool === 'string') {
    const { title, name, kind } = titled(parsed.tool);
    const args = parsed.arguments;
    if (isObject(args)) {
      const { subject, hint, key } = pickSubject(args);
      // Whole values: the row shows the short form, the folded part everything the agent sent (the node caps an entry at 16 KiB).
      const details = Object.entries(args).map(([k, v]): [string, string] => [k, asText(v)]);
      return { action: kind && kind !== 'other' ? kind : infer(Object.keys(args), hint), title, subject, code: key === 'code', name, details, raw: '' };
    }
    const shown = args === undefined || args === null ? '' : asText(args);
    // Folded too when it fits on one line: the row truncates a long one.
    return { action: kind ?? 'other', title, subject: shown.includes('\n') ? '' : shown, code: false, name, details: shown ? [['', shown]] : [], raw: '' };
  }
  // Cut short at the node's limit, or arguments that were never JSON: read what can be read, keep the rest as it came.
  const tool = stringField(text, 'tool');
  if (tool === undefined) return { action: 'other', title: '', subject: '', code: false, name: '', details: [], raw: text };
  const { title, name, kind } = titled(tool);
  let subject = '';
  let hint: ToolAction = 'other';
  let code = false;
  for (const [key, h] of SUBJECTS) {
    const s = stringField(text, key);
    if (s) { subject = s.split('\n')[0] as string; hint = h; code = key === 'code'; break; }
  }
  const at = text.indexOf('"arguments"');
  const rest = at >= 0 ? text.slice(text.indexOf(':', at) + 1).replace(/\}$/, '').trim() : '';
  return { action: kind && kind !== 'other' ? kind : infer(EDIT_KEYS.filter((k) => text.includes(`"${k}"`)), hint), title, subject, code, name, details: rest && rest !== 'null' ? [['', rest]] : [], raw: '' };
}

// The object at the start of an approval's detail: each of its own keys with its value, in the order they came. A detail the machine cut
// ends in "…": then the values that came whole, and in `cut` the key whose value did not ('' when the cut fell between two). Undefined for
// anything else that is not one JSON object, and for a key that stands twice: two readers may take either, so the text is shown as it came.
function ownKeys(s: string): { entries: Map<string, unknown>; cut?: string; cutText: string } | undefined {
  const entries = new Map<string, unknown>();
  const whole = !s.endsWith('…');
  const end = whole ? s.length : s.length - 1;
  const cutAt = (key: string, text = '') => (whole ? undefined : { entries, cut: key, cutText: text });
  let i = 1;
  const blank = () => { while (i < end && /[ \t\r\n]/.test(s[i] as string)) i++; };
  // From `i` to the end of the string or value that starts there: strings and brackets inside it are passed over whole.
  const past = (stop: RegExp): string | undefined => {
    const from = i;
    let depth = 0;
    let quoted = false;
    for (; i < end; i++) {
      const c = s[i] as string;
      if (quoted) { if (c === '\\') i++; else if (c === '"') quoted = false; } else if (c === '"') quoted = true;
      else if (depth === 0 && stop.test(c)) return s.slice(from, i);
      else if (c === '{' || c === '[') depth++;
      else if (c === '}' || c === ']') depth--;
    }
    return undefined;
  };
  for (;;) {
    blank();
    if (i >= end) return cutAt('');
    if (s[i] === '}' && entries.size === 0) return whole && i === end - 1 ? { entries, cutText: '' } : undefined;
    if (s[i] !== '"') return undefined;
    const name = past(/:/);
    if (name === undefined) return cutAt('');
    i++;
    blank();
    const from = i;
    const value = past(/[,}]/);
    let key: unknown;
    try { key = JSON.parse(name); } catch { return undefined; }
    if (typeof key !== 'string' || entries.has(key)) return undefined;
    if (value === undefined) return cutAt(key, s.slice(from, end));
    try { entries.set(key, JSON.parse(value)); } catch { return undefined; }
    if (s[i] === '}') return whole && i === end - 1 ? { entries, cutText: '' } : undefined;
    i++;
  }
}

// A tool's or a kind's bare name is no word on what it is asked for; `permission` is what the bridge writes when the agent gave none at all.
const BARE = new Set([...Object.keys(KINDS), 'permission', 'switch_mode', 'run_command', 'run', 'bash', 'shell', 'exec', 'command', 'terminal', 'write',
  'write_file', 'edit_file', 'multiedit', 'notebookedit', 'patch', 'apply_patch', 'read_file', 'delete_file']);
/** Whether a request names only a kind of call, with no command, file or other word (F518954): nobody can judge that. */
export const saysNothing = (a: { action: string; detail: string }): boolean =>
  ['', '{}', 'null'].includes(a.detail.trim()) && BARE.has(a.action.trim().toLowerCase());

/** What the machine itself put into an approval's detail (F518955, F518956; `docs/specs/adapter-protocol.md`): every file the request changes
 *  where the agent's own input does not name them all, and, for a request with more than one way to allow it, all of those by name with the
 *  one that Allow takes. Only keys that came whole count; the agent cannot write the choices itself (the bridge moves its input then). */
export interface AskSays { files: string[]; choices?: { names: string[]; takes: string } }
function saysOf(entries: ReadonlyMap<string, unknown>): AskSays {
  const texts = (v: unknown): string[] => (Array.isArray(v) && v.every((x) => typeof x === 'string') ? v as string[] : []);
  const names = texts(entries.get('choices'));
  const takes = entries.get('allow_takes');
  return { files: texts(entries.get('files')), ...(names.length > 1 && typeof takes === 'string' && names.includes(takes) ? { choices: { names, takes } } : {}) };
}
export function askSays(detail: string): AskSays {
  const s = detail.trim();
  return saysOf((s.startsWith('{') && ownKeys(s)?.entries) || new Map());
}

// The start of a JSON text whose end was cut off, without an escape the cut went through (at most `\\ud83d\\udc` of a pair).
function cutString(text: string): string | undefined {
  for (let end = text.length; end >= Math.max(1, text.length - 12); end--) {
    try { const v: unknown = JSON.parse(`${text.slice(0, end)}"`); if (typeof v === 'string' && !/[\ud800-\udbff]$/.test(v)) return v; } catch { /* the cut is inside an escape */ }
  }
  return undefined;
}

/** An approval's detail in words, and the names of what those words leave out (F518952), both from one reading of it.
 *
 *  A chat agent's detail is its raw input as JSON, often cut with "…"; when it reads as an object the window shows its command or file.
 *  Anything else is shown exactly as it came, and then nothing is left out. `left` names every other key of the object but an empty one
 *  (null) and the agent's own `description` where that is plain text, which most agents always send. What `askSays` reads is drawn beside
 *  the words, so it is in neither. `plan` (F518957): the words are the agent's plan, as far as it came ("…" where it was cut), for the card to
 *  draw as a text of its own; a request with a command or a file is never one. */
export function readDetail(detail: string): { text: string; left: string[]; plan?: true } {
  const asCame = { text: detail, left: [] };
  const s = detail.trim();
  if (!s.startsWith('{')) return asCame;
  const own = ownKeys(s);
  if (!own) return asCame;
  const { cut, cutText } = own;
  const says = saysOf(own.entries);
  const drawn = [...(says.files.length ? ['files'] : []), ...(says.choices ? ['choices', 'allow_takes'] : [])];
  const entries = new Map([...own.entries].filter(([k]) => !drawn.includes(k)));
  const without = (shown: readonly string[]) => [
    ...[...entries].filter(([k, v]) => !shown.includes(k) && v !== null && !(k === 'description' && typeof v === 'string')).map(([k]) => k),
    ...(cut && !(cut === 'description' && cutText.startsWith('"')) ? [cut] : []),
  ];
  const { subject, key } = pickSubject(Object.fromEntries(entries), true);
  // A command or a file whose value was cut is still what the request is about.
  const cutSubject = !!cut && cut !== 'description' && SUBJECTS.some(([k]) => k === cut);
  if ((!subject || key === 'description') && !cutSubject) {
    const whole = entries.get('plan');
    const part = cut === 'plan' && cutText.startsWith('"') ? cutString(cutText) : undefined;
    if (typeof whole === 'string' && whole.trim()) return { text: whole, left: without(['plan']), plan: true };
    if (part?.trim()) return { text: `${part}…`, left: without(['plan']).filter((k) => k !== 'plan'), plan: true };
  }
  if (cut !== undefined) {
    // A cut command is never replaced by a later key, and only a text that came whole is shown in its place.
    const order = SUBJECTS.map(([k]) => k);
    const cutFirst = order.includes(cut) && order.indexOf(cut) < order.indexOf(key);
    return subject && !cutFirst && typeof entries.get(key) === 'string' ? { text: subject, left: without([key]) } : asCame;
  }
  if (subject) return { text: subject, left: without([key]) };
  if (drawn.length && [...entries.values()].every((v) => v === null)) return { text: '', left: [] };
  const plain = [...entries].filter(([, v]) => typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean').slice(0, 3);
  return plain.length ? { text: plain.map(([k, v]) => `${k}: ${String(v)}`).join(' · '), left: without(plain.map(([k]) => k)) } : asCame;
}

export const detailText = (detail: string): string => readDetail(detail).text;

// Whether the title already says the subject, so it is not shown twice ("Read src/a.rs" and "src/a.rs").
export function titleSays(title: string, subject: string): boolean {
  if (!title || !subject) return false;
  if (title.includes(subject)) return true;
  const base = subject.split(/[\\/]/).pop() ?? '';
  return base.length > 2 && title.includes(base);
}
