import { searchFold } from '../searchFold';
import type { ChatLine } from './chat';
import type { FileItem } from './files';
import { hasHidden } from './hidden';

// "@" in the composer: a file of the agent's workspace, completed folder by folder. What the agent gets is only text, the path from the
// workspace's top ("@src/cart/total.ts "), never the file. The names come from the conversation and from the machine: untrusted, shown and
// put in the box as text. Pure: reading a folder is the caller's (`AtQuery.dir` says which one).

export const MAX_FILES_SHOWN = 8;

export interface AtQuery {
  /** Where the "@" is in the text. */ start: number;
  /** The folder typed so far, without the last "/"; '' is the workspace's top. Undefined when it is not a folder inside it. */ dir: string | undefined;
  /** What is typed after that folder. */ name: string;
}
export interface FileChoice { path: string; isDir: boolean; /** Named or changed in this conversation. */ said?: boolean }

/** The longest "@" word read, in characters. */
const LOOK_BACK = 1000;
const TOKEN = /(?:^|[\s([{])@(?:"([^"\n]*)|([^\s"]*))$/u;
/** The "@" word the caret is in: at the start of a word only, so an address ("a@b.c") never opens the menu. A name with a space is typed
 *  or completed in double quotes (`@"my notes/`). Undefined when the box is not asking for a file. */
export function atQuery(text: string, caret: number): AtQuery | undefined {
  // Only the end of the text: the pattern starts again at every "(@", and 64 KB of them pasted cost two seconds on each key.
  const from = Math.max(0, caret - LOOK_BACK);
  const m = TOKEN.exec(text.slice(from, caret));
  if (!m || (from > 0 && m.index === 0 && m[0].startsWith('@'))) return undefined;
  const typed = (m[1] ?? m[2] ?? '');
  const start = caret - typed.length - (m[1] !== undefined ? 2 : 1);
  const cut = typed.lastIndexOf('/');
  const dir = cut < 0 ? '' : typed.slice(0, cut);
  return { start, dir: cut === 0 || (dir !== '' && !insidePath(dir)) ? undefined : dir, name: typed.slice(cut + 1) };
}

/** A path that stays inside the workspace and can be put in the box as it is: relative, no "." or ".." part, no character that hides or
 *  breaks the line, no double quote (it ends a quoted name). */
export const insidePath = (path: string): boolean => path !== '' && !path.startsWith('/') && !/^[a-z]:/i.test(path) && !/["\n\r\t]/.test(path) && !hasHidden(path)
  && path.split('/').every((p) => p !== '' && p !== '.' && p !== '..');

/** `path` as the workspace's own: a full path under `root` without it, a relative one as it is; undefined for one that is elsewhere. */
export function fromRoot(path: string, root?: string): string | undefined {
  const windows = /^[a-z]:[\\/]|^\\\\/i.test(root ?? path);
  const p = windows ? path.replace(/\\/g, '/') : path;
  const r = (windows ? (root ?? '').replace(/\\/g, '/') : root ?? '').replace(/\/+$/, '');
  const same = windows ? (s: string) => s.toLowerCase() : (s: string) => s;
  const rel = r && same(p).startsWith(`${same(r)}/`) ? p.slice(r.length + 1) : p.replace(/^\.\//, '');
  return insidePath(rel) ? rel : undefined;
}

/** The files this conversation named or changed, the latest first, each once. */
export function saidFiles(lines: readonly ChatLine[], root?: string): string[] {
  const seen = new Set<string>();
  for (let i = lines.length - 1; i >= 0; i--) {
    const l = lines[i] as ChatLine;
    if (l.role !== 'agent') continue;
    for (const raw of [...(l.kind === 'diff' ? [l.path] : []), ...(l.locations ?? []).map((p) => p.path)]) {
      const path = raw && fromRoot(raw, root);
      if (path) seen.add(path);
    }
  }
  return [...seen];
}

/** What the menu offers: this conversation's files, then what is in the typed folder (`listing`, undefined while it is not read), names
 *  that start with what is typed before names that contain it. A file the machine keeps private (ADR-0080) is never offered, and neither is
 *  what the conversation says about it once its folder is known; a name that starts with a dot only when a dot is typed. */
export function fileChoices(q: AtQuery, said: readonly string[], listing: readonly FileItem[] | undefined, max = MAX_FILES_SHOWN): FileChoice[] {
  if (q.dir === undefined) return [];
  const term = searchFold(q.name);
  const head = q.dir === '' ? '' : `${q.dir}/`;
  const base = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  const secret = new Set((listing ?? []).filter((f) => f.secret).map((f) => head + f.name));
  const rank = (name: string) => { const n = searchFold(name); return n.startsWith(term) ? 0 : n.includes(term) ? 1 : 2; };
  const byRank = <T,>(list: readonly T[], name: (t: T) => string): T[] => [0, 1].flatMap((r) => list.filter((t) => rank(name(t)) === r));
  const talked = byRank(said.filter((p) => p.startsWith(head) && !secret.has(p)), base);
  const here = byRank((listing ?? []).filter((f) => !f.secret && (!f.name.startsWith('.') || q.name.startsWith('.')) && insidePath(head + f.name)), (f) => f.name);
  const out = new Map<string, FileChoice>();
  // Half of the rows at most for the conversation's files while the folder has something to offer, so it is never pushed out of sight.
  const room = here.length ? Math.max(max >> 1, max - here.length) : max;
  for (const p of talked.slice(0, room)) out.set(p, { path: p, isDir: false, said: true });
  for (const f of here) { if (out.size >= max) break; const path = head + f.name; if (!out.has(path)) out.set(path, { path, isDir: f.isDir }); }
  return [...out.values()];
}

/** The box after choosing: only the "@" word the caret is in is replaced. A file ends with a space and the person goes on writing; a folder
 *  ends with "/" and the menu goes on inside it. */
export function applyFile(text: string, caret: number, q: AtQuery, c: FileChoice): { text: string; caret: number } {
  const quoted = text[q.start + 1] === '"';
  let end = caret;
  if (quoted) { const m = /^[^"\n]*"/.exec(text.slice(caret)); if (m) end += m[0].length; } else end += (/^[^\s"]*/.exec(text.slice(caret)) as RegExpExecArray)[0].length;
  const rest = text.slice(end);
  const quote = quoted || /\s/.test(c.path);
  const word = `@${quote ? '"' : ''}${c.path}${c.isDir ? '/' : quote ? '"' : ''}`;
  const gap = c.isDir || rest.startsWith(' ') ? '' : ' ';
  const head = text.slice(0, q.start) + word + gap;
  return { text: head + rest, caret: head.length + (!c.isDir && gap === '' ? 1 : 0) };
}
