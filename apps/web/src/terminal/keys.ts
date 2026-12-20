// ADR-0067 rung 2: the keys a touch keyboard does not have, as the bytes a terminal program expects. Pure: the key bar draws the
// buttons, this decides what each one sends.

export type BarKey = 'esc' | 'tab' | 'up' | 'down' | 'left' | 'right';
export const BAR_KEYS: readonly BarKey[] = ['esc', 'tab', 'left', 'up', 'down', 'right'];

const ARROW: Record<'up' | 'down' | 'right' | 'left', string> = { up: 'A', down: 'B', right: 'C', left: 'D' };

// `appCursor`: the program asked for application cursor keys (DECCKM, as vim and less do), so an arrow is `ESC O x` instead of
// `ESC [ x`. With Ctrl held an arrow carries the modifier (`ESC [ 1 ; 5 x`, what xterm sends), whatever the cursor mode.
export function keyBytes(key: BarKey, { ctrl = false, appCursor = false }: { ctrl?: boolean; appCursor?: boolean } = {}): string {
  switch (key) {
    case 'esc': return '\x1b';
    case 'tab': return '\t';
    default: {
      const c = ARROW[key];
      if (ctrl) return `\x1b[1;5${c}`;
      return appCursor ? `\x1bO${c}` : `\x1b[${c}`;
    }
  }
}

// What Ctrl plus one typed character sends (the C0 control codes, as a terminal keyboard makes them): a letter or `@ [ \ ] ^ _` is
// its code with the top bits cleared, space and `2` are NUL, `3`-`7` are ESC to US, `8` and `?` are DEL. Anything else has no control
// form and is sent as typed.
export function ctrlChar(ch: string): string {
  if (ch.length !== 1) return ch;
  const c = ch.charCodeAt(0);
  if ((c >= 0x61 && c <= 0x7a) || (c >= 0x40 && c <= 0x5f)) return String.fromCharCode(c & 0x1f);
  if (ch === ' ' || ch === '2') return '\x00';
  if (ch >= '3' && ch <= '7') return String.fromCharCode(c - 0x33 + 0x1b);
  if (ch === '8' || ch === '?') return '\x7f';
  return ch;
}

// Text from the touch keyboard while Ctrl is on: one typed character becomes its control code. Longer input (a word the keyboard
// completed, a paste) is sent as it is, so Ctrl never garbles text.
export function withCtrl(data: string): string {
  return [...data].length === 1 ? ctrlChar(data) : data;
}

// ---- Keyboard shortcuts of a terminal window (not sent to the program) ----

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

export type Shortcut = 'copy' | 'find';

// Ctrl+C belongs to the program (it interrupts), so a terminal copies with Ctrl+Shift+C (and Ctrl+Insert); on a Mac it is Cmd+C. Find is
// Ctrl+Shift+F (Cmd+F on a Mac), since Ctrl+F belongs to the program too.
export function shortcut(e: KeyLike, mac: boolean): Shortcut | undefined {
  const k = e.key.toLowerCase();
  if (mac) {
    if (e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) return k === 'c' ? 'copy' : k === 'f' ? 'find' : undefined;
    return undefined;
  }
  if (e.ctrlKey && !e.altKey && !e.metaKey) {
    if (e.shiftKey && k === 'c') return 'copy';
    if (!e.shiftKey && k === 'insert') return 'copy';
    if (e.shiftKey && k === 'f') return 'find';
  }
  return undefined;
}

// ---- Keys with modifiers that a plain terminal cannot tell apart ----
// Shift+Enter and Enter are both CR in a plain terminal, yet a program (a coding agent's prompt, an editor) wants to tell "new line"
// from "send". Programs say so by switching on the CSI u keyboard protocol (`CSI > flags u`, flag 1: "disambiguate") or xterm's
// modifyOtherKeys (`CSI > 4 ; level m`). Only then does the window send these keys in the longer forms; a program that did not ask
// gets exactly the bytes it always got.

export interface EnhancedKeys {
  /** The CSI u keyboard flags the program set (0: off). */
  csiU: number;
  /** The modifyOtherKeys level the program set (0: off). */
  modifyOtherKeys: number;
}

const CODE: Record<string, number> = { Enter: 13, Tab: 9, Backspace: 127 };

export function enhancedKey(e: KeyLike, m: EnhancedKeys): string | undefined {
  const code = CODE[e.key];
  if (code === undefined || e.metaKey) return undefined;
  const mod = 1 + (e.shiftKey ? 1 : 0) + (e.altKey ? 2 : 0) + (e.ctrlKey ? 4 : 0);
  if (mod === 1) return undefined;
  // Shift+Tab already has its own legacy form (`CSI Z`) that every program understands.
  if (e.key === 'Tab' && mod === 2) return undefined;
  if (m.csiU & 1) return `\x1b[${code};${mod}u`;
  if (m.modifyOtherKeys > 0) return `\x1b[27;${mod};${code}~`;
  return undefined;
}

// Option+Left and Option+Right move a word in a Mac terminal: Terminal.app and iTerm send `ESC b` and `ESC f`, which zsh, bash and readline
// bind by default. xterm.js 6 sends xterm's `CSI 1 ; 3 D` / `CSI 1 ; 3 C` instead, which a default zsh has no binding for, so `;3D` landed
// in the line (t-395 F3). A program that switched on an enhanced keyboard protocol gets xterm's form, which it asked for.
export function macWordKey(e: KeyLike, mac: boolean, m: EnhancedKeys): string | undefined {
  if (!mac || !e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return undefined;
  if (m.csiU !== 0 || m.modifyOtherKeys > 0) return undefined;
  if (e.key === 'ArrowLeft') return '\x1bb';
  if (e.key === 'ArrowRight') return '\x1bf';
  return undefined;
}

// Command+Left, Command+Right and Command+Backspace go to the line's start and end and delete back to its start in a Mac text field;
// a Mac terminal sends `^A`, `^E` and `^U` for them, which zsh, bash and readline bind by default. xterm.js sends nothing for the
// arrows and `DEL` for Backspace (t-395 finding 7). As with Option+arrow, a program that switched on an enhanced keyboard protocol
// gets what xterm.js sends, and other systems never take these keys: Ctrl+arrow there stays the program's.
export function macLineKey(e: KeyLike, mac: boolean, m: EnhancedKeys): string | undefined {
  if (!mac || !e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return undefined;
  if (m.csiU !== 0 || m.modifyOtherKeys > 0) return undefined;
  if (e.key === 'ArrowLeft') return '\x01';
  if (e.key === 'ArrowRight') return '\x05';
  if (e.key === 'Backspace') return '\x15';
  return undefined;
}

// The bytes a key with modifiers sends in place of what xterm.js would send, or undefined to leave it to xterm.js (and to the browser).
// Only while the terminal itself has the focus: in a browser Command+Left and Command+Right are Back and Forward, so elsewhere they are
// left alone.
export function terminalKey(e: KeyLike, o: { mac: boolean; enhanced: EnhancedKeys; focused: boolean }): string | undefined {
  if (!o.focused) return undefined;
  return enhancedKey(e, o.enhanced) ?? macWordKey(e, o.mac, o.enhanced) ?? macLineKey(e, o.mac, o.enhanced);
}

// ---- Alt+V: an image on the clipboard (ADR-0199 step 4) ----
// Some agents paste an image by their own key, Alt+V. In a pane that takes images, Alt+V reads the clipboard: an image there goes as a
// pasted one does (uploaded, its path typed). Anything else (text, nothing, a read the browser refuses) and the key reaches the program
// exactly as before: xterm.js sends Alt+V as `ESC v` on Windows and Linux. On a Mac, Option+V types a character (Option is not Meta in
// the window), so it is left alone there; Command+V already pastes an image.

/** How long Alt+V waits for the clipboard (a browser's first-use question, a "Paste" callout) before the program gets the key itself. */
export const ALT_IMAGE_WAIT_MS = 2000;

/** The bytes the program gets for Alt+V when no image is taken, or undefined for any other key (and on a Mac). AltGr (Ctrl+Alt), a
 *  typing key on many layouts, is never taken. */
export function altImageKey(e: KeyLike, mac: boolean): string | undefined {
  if (mac || !e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return undefined;
  return e.key === 'v' || e.key === 'V' ? '\x1bv' : undefined;
}

/** The images on a clipboard that holds images and no plain text (text always wins, as with a paste), else undefined: also when the
 *  browser refuses the read. Each is named for its place, since a clipboard image has no file name. */
export async function clipboardImages(c: Pick<Clipboard, 'read'>): Promise<File[] | undefined> {
  let items: ClipboardItems;
  try { items = await c.read(); } catch { return undefined; }
  if (items.some((i) => i.types.includes('text/plain'))) return undefined;
  const files: File[] = [];
  for (const item of items) {
    const type = item.types.find((t) => t.startsWith('image/'));
    if (!type) continue;
    try {
      const blob = await item.getType(type);
      files.push(new File([blob], `clipboard-${files.length + 1}.${type.slice(6).replace(/[^a-z0-9]/g, '')}`, { type }));
    } catch { /* this one could not be read: the others still go */ }
  }
  return files.length > 0 ? files : undefined;
}

/** The CSI u keyboard protocol's flag stack: push, pop, set and the query reply (`CSI ? flags u`). */
export class CsiUFlags {
  private stack: number[] = [];
  flags = 0;
  push(f: number) {
    if (this.stack.length === 32) this.stack.shift();
    this.stack.push(this.flags);
    this.flags = f & 31;
  }
  pop(n = 1) { for (let i = 0; i < Math.max(1, n); i++) this.flags = this.stack.pop() ?? 0; }
  /** mode 1 sets the given bits, 2 adds them, 3 clears them. */
  set(f: number, mode: number) { f &= 31; this.flags = mode === 2 ? this.flags | f : mode === 3 ? this.flags & ~f : f; }
  reset() { this.stack = []; this.flags = 0; }
  reply(): string { return `\x1b[?${this.flags}u`; }
}

/** What a program has switched on for the keyboard: the CSI u flags and the modifyOtherKeys level. */
export class KeyboardProtocols {
  readonly csiU = new CsiUFlags();
  modifyOtherKeys = 0;
  /** A full terminal reset (RIS) switches both off. */
  fullReset() { this.csiU.reset(); this.modifyOtherKeys = 0; }
  get enhanced(): EnhancedKeys { return { csiU: this.csiU.flags, modifyOtherKeys: this.modifyOtherKeys }; }
}

/** The part of the terminal's escape-sequence parser that the keyboard protocols use (xterm's `parser` fits it). */
export interface KeyParser {
  registerCsiHandler(id: { prefix?: string; final: string }, cb: (params: (number | number[])[]) => boolean | Promise<boolean>): unknown;
  registerEscHandler(id: { final: string }, cb: () => boolean | Promise<boolean>): unknown;
}

/** Wires the protocols' sequences to `k`; `reply` sends the answer to the program's query (`CSI ? u`). */
export function registerKeyboardProtocols(p: KeyParser, k: KeyboardProtocols, reply: (data: string) => void): void {
  p.registerCsiHandler({ prefix: '>', final: 'u' }, (a) => { k.csiU.push(Number(a[0] ?? 0)); return true; });
  p.registerCsiHandler({ prefix: '<', final: 'u' }, (a) => { k.csiU.pop(Number(a[0] ?? 1)); return true; });
  p.registerCsiHandler({ prefix: '=', final: 'u' }, (a) => { k.csiU.set(Number(a[0] ?? 0), Number(a[1] ?? 1)); return true; });
  p.registerCsiHandler({ prefix: '?', final: 'u' }, () => { reply(k.csiU.reply()); return true; });
  p.registerCsiHandler({ prefix: '>', final: 'm' }, (a) => { if (Number(a[0]) === 4) k.modifyOtherKeys = Number(a[1] ?? 0); return false; });
  // A full reset (RIS, `ESC c`: what `reset` sends after a program crashed with a protocol on) switches them off too, as kitty and
  // xterm do; xterm's own reset still runs, so the handler lets it (audit F940).
  p.registerEscHandler({ final: 'c' }, () => { k.fullReset(); return false; });
}
