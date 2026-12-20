// A file dropped on the desktop app's window (docs/design/file-drop.md, option (a), the maintainer's choice of 2026-12-04).
//
// Only the desktop app's shell knows a dropped file's path (a browser gives none), and only it knows which machine this one is. On a
// drop it calls `window.__agoraDrop` with the paths, the drop point in the webview's logical pixels, the webview's logical width and
// this machine's node id on this hub (apps/desktop/src-tauri/src/drop.rs). Here the page finds the pane under the point:
// - a terminal or a chat of an agent on this machine gets the paths, quoted for any shell, separated and followed by a space as a Mac
//   terminal pastes them, never with Enter: a terminal through its paste (the same gate as ⌘V and typing), a chat into its message box;
// - a pane on another machine, or a name that cannot be pasted safely, gets a note and nothing is sent;
// - anywhere else nothing happens.
// A browser gets nothing new: nothing calls the function there, and it is only installed inside the desktop app.
import { inDesktopApp, shellInvoke } from './desktopShell';
import { hasHidden } from './hidden';

export interface DropEvent {
  paths: string[];
  leftOut: number; // paths the shell could not hand over as text, or over its limit
  x: number;
  y: number;
  width: number; // the webview's logical width, to scale the point to CSS pixels
  local?: string; // this machine's node id on this hub; absent when its node is not joined to this hub
  windows: boolean;
  /** The shell's id for this drop (t-11721): a pane of another machine may ask it for a dropped image's bytes by it. Older shells send none. */
  dropId?: string;
}

export type DropNote = 'elsewhere' | 'unsafe';
export type DropResult = 'pasted' | 'images' | DropNote | 'none';

/** Why a dropped file was not handed over as an image (the shell's stable codes, t-11721), in the words of an image refusal. */
export type DropRefusal = 'type' | 'too-large' | 'other';

// What a pane registers: its machine (`machineKey` of its agent), how it takes text, and how it shows a note.
export interface DropPane {
  machine: string;
  take(text: string): void;
  note(note: DropNote): void;
  /** ADR-0199 (t-11708): a pane that sends images to its agent's machine takes a drop's images there, when that machine is another one. */
  takeImages?(files: File[], refused: readonly DropRefusal[]): void;
}

/** Most files of one drop read as images for a pane of another machine (ADR-0199: 6 a message); more keeps today's note. */
export const MAX_DROP_IMAGES = 6;
/** The shell's reading of one dropped file (`read_dropped_image`), its bytes or its refusal code. */
export type ReadDropped = (dropId: string, index: number) => Promise<Uint8Array>;

// Most paths one drop pastes; the shell sends no more than this either.
export const MAX_DROP_PATHS = 64;
// How long a pane shows a drop's note.
export const DROP_NOTE_MS = 6000;
// The words of a note (locales/<lang>/web.ftl).
export const dropNoteKey = (n: DropNote): 'drop-elsewhere' | 'drop-unsafe' => (n === 'elsewhere' ? 'drop-elsewhere' : 'drop-unsafe');

const num = (v: unknown): number | undefined => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);

// The shell's call, checked: anything malformed is no drop at all.
export function parseDrop(raw: unknown): DropEvent | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return undefined;
  const o = raw as Record<string, unknown>;
  const x = num(o.x), y = num(o.y), width = num(o.width), leftOut = num(o.left_out);
  if (x === undefined || y === undefined || width === undefined || leftOut === undefined || leftOut < 0) return undefined;
  if (!Array.isArray(o.paths) || o.paths.length > MAX_DROP_PATHS || !o.paths.every((p) => typeof p === 'string')) return undefined;
  if (o.local !== null && o.local !== undefined && typeof o.local !== 'string') return undefined;
  if (typeof o.windows !== 'boolean') return undefined;
  // A drop id is the shell's own token: short and printable, else it is not used (the drop is still one, as from an older shell).
  const dropId = typeof o.drop_id === 'string' && /^[\x21-\x7e]{1,64}$/.test(o.drop_id) ? o.drop_id : undefined;
  return { paths: o.paths as string[], leftOut, x, y, width, local: typeof o.local === 'string' && o.local ? o.local : undefined, windows: o.windows,
    ...(dropId ? { dropId } : {}) };
}

// A control character (a line break above all: it would submit) is never pasted; neither is an empty name. Nor is a format character
// (bidi controls such as U+202E, zero-width ones) or a line or paragraph separator: the pasted line would read differently from what
// runs once the person presses Enter.
const CONTROL = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Cf}]/u;
// macOS and Linux: the page does not know the pane's shell, so it pastes one form that sh, bash, zsh, fish and pwsh all read as one word
// (F2425; single quotes are not that form: fish reads `\'` inside them as an escape, and pwsh closes them at U+2018 to U+201B and reads
// `'\''` as more words). A name of only these characters needs no quotes (no `,`: pwsh reads `a,b` as two words); anything else goes
// in double quotes. A name with what any of them still reads inside double quotes is refused rather than escaped: `$` (every shell's
// variables), the backtick (sh, bash and zsh's commands; pwsh's escape), `\` (an escape in all of them), `!` (bash and zsh's history),
// `"` and the typographic double quotes U+201C to U+201E (which pwsh reads as `"`). `'`, `’` and the other single quotes are plain
// inside double quotes everywhere.
const POSIX_PLAIN = /^[A-Za-z0-9_+:./-]+$/;
const POSIX_REFUSED = /["$`\\!\u201c-\u201e]/;
// Windows: double quotes, which both cmd and PowerShell read as one word with spaces, `&`, `^`, `(`, `)`, `'` and `;` inside. What
// either still expands there is refused rather than escaped, since the pane's shell may be either: `%` (cmd's variables, which no
// escape stops on a command line), `!` (cmd's delayed expansion), `$` and the backtick (PowerShell's variables and escapes). `"` is
// not allowed in a Windows name anyway. PowerShell also takes the typographic quotes U+2018 to U+201E as quotes: `”` would close
// our `"` (F2424), so those are refused too.
const WINDOWS_PLAIN = /^[A-Za-z0-9_.:\\/-]+$/;
const WINDOWS_REFUSED = /["%!$`\u2018-\u201e]/;

// One path quoted for the pane's shell, or undefined when it cannot be pasted safely.
export function quotePath(path: string, windows: boolean): string | undefined {
  if (!path || CONTROL.test(path) || hasHidden(path)) return undefined;
  if (windows) {
    if (WINDOWS_REFUSED.test(path)) return undefined;
    if (WINDOWS_PLAIN.test(path)) return path;
    // Backslashes just before the closing quote would escape it for a program that splits its own command line: double the whole run.
    return `"${path.replace(/\\+$/, (tail) => tail + tail)}"`;
  }
  if (POSIX_REFUSED.test(path)) return undefined;
  if (POSIX_PLAIN.test(path)) return path;
  return `"${path}"`;
}

// The text a drop pastes: every path quoted, each followed by a space. All or nothing: one name that cannot be pasted, or a path the
// shell had to leave out, and nothing is pasted (half a drop would read as all of it).
export function dropText(paths: readonly string[], windows: boolean, leftOut = 0): string | undefined {
  if (paths.length === 0 || leftOut > 0 || paths.length > MAX_DROP_PATHS) return undefined;
  const quoted = paths.map((p) => quotePath(p, windows));
  if (quoted.some((q) => q === undefined)) return undefined;
  return quoted.map((q) => `${q} `).join('');
}

// The drop point in the page's CSS pixels: the shell's logical pixels, scaled by the page's zoom (its CSS width over the webview's
// logical width).
export function cssPoint(e: Pick<DropEvent, 'x' | 'y' | 'width'>, innerWidth: number): { x: number; y: number } {
  const ratio = e.width > 0 && innerWidth > 0 ? innerWidth / e.width : 1;
  return { x: e.x * ratio, y: e.y * ratio };
}

const panes = new WeakMap<Element, DropPane>();

// A pane's element takes drops while it is registered; the returned function ends that.
export function registerDropPane(el: Element, pane: DropPane): () => void {
  panes.set(el, pane);
  return () => { if (panes.get(el) === pane) panes.delete(el); };
}

// The registered pane that holds this element, if any.
export function paneAt(el: Element | null): DropPane | undefined {
  for (let e: Element | null = el; e; e = e.parentElement) {
    const p = panes.get(e);
    if (p) return p;
  }
  return undefined;
}

const dropRefusal = (e: unknown): DropRefusal | 'not-image' => {
  const code = typeof e === 'string' ? e : typeof e === 'object' && e !== null ? String((e as { code?: unknown; message?: unknown }).code ?? (e as { message?: unknown }).message ?? '') : '';
  return code.includes('drop.not_image') ? 'not-image' : code.includes('drop.too_large') ? 'too-large' : 'other';
};

/**
 * The images of a drop on a pane of another machine (t-11721): each dropped file is read by the shell, which hands over only a regular
 * file of this drop of at most 8 MiB that starts as an image does (the page checks its bytes again). Undefined when none of them is an
 * image: the usual drop of other files keeps today's note.
 */
export async function droppedImages(e: Pick<DropEvent, 'paths' | 'dropId'>, read: ReadDropped): Promise<{ files: File[]; refused: DropRefusal[] } | undefined> {
  if (!e.dropId) return undefined;
  const files: File[] = [];
  const refused: DropRefusal[] = [];
  let notImage = 0;
  for (let i = 0; i < e.paths.length; i++) {
    try {
      const bytes = await read(e.dropId, i);
      const name = e.paths[i]!.split(/[\\/]/).pop() || 'image';
      files.push(new File([bytes as BlobPart], name));
    } catch (err) {
      const r = dropRefusal(err);
      if (r === 'not-image') { notImage++; refused.push('type'); } else refused.push(r);
    }
  }
  if (files.length === 0 && notImage === e.paths.length) return undefined;
  return { files, refused };
}

export function handleDrop(raw: unknown, at: (x: number, y: number) => Element | null, innerWidth: number, read?: ReadDropped): DropResult {
  const e = parseDrop(raw);
  if (!e) return 'none';
  const point = cssPoint(e, innerWidth);
  const pane = paneAt(at(point.x, point.y));
  if (!pane) return 'none';
  if (!e.local || pane.machine !== e.local) {
    const take = pane.takeImages;
    if (take && read && e.dropId && e.leftOut === 0 && e.paths.length > 0 && e.paths.length <= MAX_DROP_IMAGES) {
      void droppedImages(e, read).then((got) => { if (got) take(got.files, got.refused); else pane.note('elsewhere'); }, () => pane.note('elsewhere'));
      return 'images';
    }
    pane.note('elsewhere');
    return 'elsewhere';
  }
  const text = dropText(e.paths, e.windows, e.leftOut);
  if (text === undefined) { pane.note('unsafe'); return 'unsafe'; }
  pane.take(text);
  return 'pasted';
}

interface DropWindow { __agoraDrop?: (raw: unknown) => void }

// Inside the desktop app only: the function the shell calls on a drop.
export function installDesktopDrop(w: (Window & DropWindow) | undefined = typeof window !== 'undefined' ? window : undefined): void {
  if (!w || !inDesktopApp(w)) return;
  const invoke = shellInvoke(w);
  // t-11721: the shell's reading of one file of its latest drop, as raw bytes (Tauri gives an ArrayBuffer or a list of numbers).
  const read: ReadDropped | undefined = invoke ? async (dropId, index) => {
    const v = await invoke('read_dropped_image', { dropId, index });
    if (v instanceof ArrayBuffer) return new Uint8Array(v);
    if (v instanceof Uint8Array) return v;
    if (Array.isArray(v) && v.every((b) => typeof b === 'number')) return Uint8Array.from(v as number[]);
    throw new Error('drop.unreadable');
  } : undefined;
  w.__agoraDrop = (raw: unknown) => { handleDrop(raw, (x, y) => w.document.elementFromPoint(x, y), w.innerWidth, read); };
}
