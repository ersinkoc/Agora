// The renderer behind an interface (ADR-0017): xterm.js today, swappable for a WebAssembly emulator once the
// choice is measured against the budgets in ADR-0022. Nothing outside this folder imports xterm.
import { subscribeLanguage, t } from '../i18n';
import { isContextMenuKey } from '../keys/strokes';
import { writeClipboardText } from '../net/clipboard';
import { copyOrSay } from '../net/copyRefused';
import { SearchAddon } from '@xterm/addon-search';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { WebglAddon } from '@xterm/addon-webgl';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Terminal, type IBufferRange } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { terminalTheme } from './palette';
import { fitOf } from './fit';
import { terminalFontFamily } from './fonts';
import { type TerminalPrefs, terminalPrefs, terminalSize } from './prefs';
import { clipboardOffer } from './clipboard';
import { PasteGate, type PasteConfirm } from './paste';
import { inDesktopApp } from '../net/desktopShell';
import type { DropRefusal } from '../net/desktopDrop';
import { shellClipboardImage, type ClipboardImage } from '../net/desktopClipboard';
import { SchemeReport, drawnOf } from './schemeReport';
import { ALT_IMAGE_WAIT_MS, altImageKey, clipboardImages, KeyboardProtocols, registerKeyboardProtocols, shortcut, terminalKey } from './keys';
import { openLink, safeLink } from './links';
import { type PluginLinkHost, type TerminalPluginLink, pluginLinkProvider } from './pluginLinks';
import { searchDecorations, toHex } from './searchColours';
import { followMouseEncoding } from './mouse';
import { TouchScroll, Wheel, type WheelAction } from './wheel';
import { keepWidthsMeasured } from './widthCache';

/** Images for the pane, and why others with them cannot go. */
export type TakeImages = (files: File[], refused?: readonly DropRefusal[]) => void;

export interface TerminalRenderer {
  mount(el: HTMLElement): void;
  // `done` (ADR-0139): runs once the bytes are taken, so the window pays the hub for them then.
  write(bytes: Uint8Array, done?: () => void): void;
  /** Repaints from an ANSI snapshot, in one paint (after a reconnect or when the client fell behind), after the history the node sent
   * before it (kind 4, ADR-0100), when there is one. */
  reset(snapshot: Uint8Array, history?: Uint8Array): void;
  /** ADR-0100 Amendment B: replaces everything the terminal holds (both screens and the scrollback) with the node's history and its
   *  snapshot, as a first open draws it. Used only when the history holds at least as many lines as the terminal's own. */
  rebuild(snapshot: Uint8Array, history: Uint8Array): void;
  /** ADR-0100 Amendment B (t-8862 fix): the last `n` lines of the scrollback that hold text (a wrapped line joined, trailing spaces
   *  dropped), to compare with a replay's ([`replayTail`]). */
  historyTail(n: number): string[];
  /** How many lines the terminal's own history holds (ADR-0100 Amendment B: its scrollback's lines, a wrapped one counted once), for deciding
   *  whether a replay would replace any of them. */
  historyLines(): number;
  /** Whether the cursor is in the upper half of the screen shown: what covers the top would cover where the person types. */
  cursorHigh?(): boolean;
  /** Shows the terminal at the size the node reports (which may be smaller than the element: it is shared, see sizing.ts). */
  resize(cols: number, rows: number): void;
  /** Size that fits the mounted element, to report to the node. Measures only: the terminal keeps its size. */
  measure(): { cols: number; rows: number } | undefined;
  /** What the user typed or the mouse reported. `binary`: each character is one byte as it is (the older mouse reports), not UTF-8 text. */
  onInput(cb: (data: string, binary?: boolean) => void): void;
  /** Pastes text as the program expects it (bracketed when it asked for that); it arrives through `onInput`. */
  paste(text: string, send?: (data: string) => void): void;
  /** A paste with a line break, without bracketed paste: nothing is sent until the person confirms it. */
  onPasteConfirm(cb: (text: string, decide: (paste: boolean) => void) => void): void;
  /** ADR-0199: where a paste of files with no text goes; a renderer without it ignores image pastes. */
  /** `takes` says whether the pane takes images now: only then does Alt+V read the clipboard (ADR-0199 step 4). */
  onImagePaste?(cb: TakeImages | undefined, takes?: () => boolean): void;
  /** Whether the program asked for application cursor keys (DECCKM), which changes the bytes an arrow sends. */
  applicationCursor(): boolean;
  focus(): void;
  setFontSize(px: number): void;
  /** Line height, history size, colour lifting and copy-on-select (prefs.ts). */
  setPrefs(p: TerminalPrefs): void;
  /** Tells whether the view sits at the live bottom (false: the user scrolled up and new output is below). */
  onScrollState(cb: (atBottom: boolean) => void): void;
  scrollToBottom(): void;
  /** A program offered text for the clipboard (OSC 52); nothing is copied until the user agrees. */
  onClipboardOffer(cb: (text: string) => void): void;
  /** Copies the selection; false when nothing is selected. */
  copySelection(): boolean;
  /** The pointer is over a link (its address) or left it (undefined). */
  onLinkHover(cb: (url: string | undefined) => void): void;
  /** The program rang the bell. */
  onBell(cb: () => void): void;
  /** The find shortcut was pressed in the terminal. */
  onFindRequest(cb: () => void): void;
  /** A right click or the Menu key asked for the terminal's menu at (`x`, `y`), with or without a selection (t-5511). Not asked while the
   *  program takes the mouse and Shift is up: then the right button is the program's. The browser's own menu never opens here. */
  onMenuRequest(cb: (x: number, y: number, selected: boolean, opener: HTMLElement | undefined) => void): void;
  /** Selects the whole history and screen. */
  selectAll(): void;
  /** Finds the next (or previous) match of the text in the history and screen; false when there is none. */
  find(text: string, backwards: boolean): boolean;
  clearFind(): void;
  dispose(): void;
}

function token(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

// The 16 colours programs draw with must stay readable on the pane's background: one palette per scheme, unless the theme sets its
// own (terminal/palette.ts).
function theme() {
  const root = document.documentElement.dataset.theme;
  const light = root ? root === 'light' : !!window.matchMedia?.('(prefers-color-scheme: light)').matches;
  return terminalTheme(token, light);
}
// A token as the browser computed it (a theme may write any CSS colour, and the page's variables are what is drawn): a hidden probe takes
// the colour and its computed `rgb(…)` is read back as `#rrggbb`.
let probe: HTMLSpanElement | undefined;
// `under` is the token the variable falls back to when the theme does not set it (the terminal's background is the pane's).
function computedHex(name: string, fallback: string, under?: string): string {
  if (!probe?.isConnected) {
    probe = document.createElement('span');
    probe.hidden = true;
    document.body.append(probe);
  }
  probe.style.color = under ? `var(${name}, var(${under}, ${fallback}))` : `var(${name}, ${fallback})`;
  return toHex(getComputedStyle(probe).color) ?? toHex(token(name)) ?? (under ? toHex(token(under)) : undefined) ?? fallback;
}
// Search matches in the theme's accent mixed toward the terminal's background (searchColours.ts), read again for every search and on
// every theme change, so they follow the theme.
function searchColors() {
  return searchDecorations(computedHex('--terminal-accent', '#8c7dff', '--accent'), computedHex('--terminal-background', '#0b0d16', '--surface-0'), computedHex('--terminal-foreground', '#eef0f8', '--text'));
}
const MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

interface HoveredLink {
  uri: string;
  range: IBufferRange;
  viewportY: number;
  buffer: 'normal' | 'alternate';
}

function linkModifier(e: MouseEvent): boolean {
  return (e.ctrlKey || e.metaKey) && !(MAC ? e.altKey : e.shiftKey);
}

export class XtermRenderer implements TerminalRenderer {
  private term: Terminal;
  private searchAddon = new SearchAddon();
  private wheel = new Wheel();
  private touch = new TouchScroll();
  private touchFrame?: number;
  private keys = new KeyboardProtocols();
  // Dark or light, for a program that asks or wants to be told (schemeReport.ts).
  private scheme = new SchemeReport(() => drawnOf(computedHex('--terminal-background', '#0b0d16', '--surface-0')), (data) => this.term.input(data, false));
  // Ends the listeners put on the element this renderer was mounted in: the element outlives it (a new source mounts a new renderer
  // there), and an old wheel listener would take every event before the new terminal saw it.
  private listeners = new AbortController();
  private copyOnSelect = false;
  private clipboardCb: ((text: string) => void) | undefined;
  private pasteGate = new PasteGate();
  private pasteCb: PasteConfirm | undefined;
  // ADR-0199 (t-11708): a paste with files and no text goes here, when the pane takes images.
  private imagePasteCb: TakeImages | undefined;
  private imageKeyTakes: (() => boolean) | undefined;
  private findCb: (() => void) | undefined;
  private menuCb: ((x: number, y: number, selected: boolean, opener: HTMLElement | undefined) => void) | undefined;
  private findText: string | undefined;
  private scrollCb: ((atBottom: boolean) => void) | undefined;
  private lastAtBottom = true;
  private hoverCb: ((url: string | undefined) => void) | undefined;
  private hoveredLink: HoveredLink | undefined;
  private untrackedLinkPress = false;
  private pluginLinks?: ReturnType<typeof pluginLinkProvider>;
  private pluginScreen?: Element;
  private pluginUnderline?: HTMLSpanElement;

  constructor(plugins?: PluginLinkHost, private readonly cellChanged?: () => void) {
    const prefs = terminalPrefs();
    this.copyOnSelect = prefs.copyOnSelect;
    this.gpu = prefs.gpu;
    // Colors come from design tokens, so the terminal follows the theme.
    this.term = new Terminal({
      fontFamily: terminalFontFamily(token('--font-mono')),
      fontSize: terminalSize(),
      // A real terminal's rows are as tall as the font says: block and box-drawing characters then join.
      lineHeight: prefs.lineHeight,
      // 1 draws a program's colours as it chose them; 4 lifts the ones that are hard to read on this pane (a setting).
      minimumContrastRatio: prefs.readable ? 4 : 1,
      drawBoldTextInBrightColors: true,
      cursorStyle: 'block',
      cursorInactiveStyle: 'outline',
      rescaleOverlappingGlyphs: true,
      cursorBlink: false,
      scrollback: prefs.scrollback,
      // The wheel is decided in wheel.ts (a notch is three lines, a trackpad one line per row height).
      scrollSensitivity: 1,
      macOptionClickForcesSelection: true,
      screenReaderMode: false,
      allowProposedApi: true,
      linkHandler: { activate: this.activateLink, hover: this.hoverLink, leave: this.leaveLink, allowNonHttpProtocols: false },
      theme: theme(),
    });
    this.term.loadAddon(this.searchAddon);
    // Full-width and emoji characters take two cells, as they do on the node's screen (xterm's default width table is older).
    this.term.loadAddon(new Unicode11Addon());
    this.term.unicode.activeVersion = '11';
    this.term.loadAddon(new WebLinksAddon(this.activateLink, { hover: this.hoverLink, leave: this.leaveLink }));
    if (plugins) {
      this.pluginLinks = pluginLinkProvider(() => this.term.buffer.active, {
        ...plugins,
        show: (link) => { this.paintPluginLink(link); plugins.show(link); },
      }, () => !document.hidden && this.term.modes.mouseTrackingMode === 'none');
      this.term.registerLinkProvider(this.pluginLinks.provider);
    }
    this.term.attachCustomKeyEventHandler((e) => this.onKey(e));
    this.term.onSelectionChange(() => { if (this.copyOnSelect && this.term.hasSelection()) void this.copy(false); });
    this.term.onScroll(() => this.scrollState());
    this.term.onResize(() => { if (this.gl) this.checkGpu(); });
    this.term.onWriteParsed(() => this.scrollState());
    // The keyboard protocols a program may switch on for keys a plain terminal cannot tell apart (keys.ts).
    const p = this.term.parser;
    registerKeyboardProtocols(p, this.keys, (data) => this.term.input(data, false));
    this.scheme.register(p);
    // Mouse reports in the urxvt encoding (1015) when the program asked for it, which xterm.js does not write (mouse.ts).
    followMouseEncoding(this.term);
    // OSC 52: offered to the user, never written by itself, never answered (clipboard.ts).
    p.registerOscHandler(52, (data) => { const text = clipboardOffer(data); if (text !== undefined) this.clipboardCb?.(text); return true; });
    // A theme change repaints the terminal; the tokens have changed by the time the event fires.
    window.addEventListener('agora-theme', this.repaint);
  }

  private paintPluginLink(link: TerminalPluginLink | undefined): void {
    const screen = this.pluginScreen;
    if (!link || !screen) {
      screen?.classList.remove('terminal-plugin-link-active');
      if (this.pluginUnderline) this.pluginUnderline.hidden = true;
      return;
    }
    const { start, end } = link.range;
    const { cols, rows } = this.term;
    const line = start.y - this.term.buffer.active.viewportY;
    if (line < 1 || line > rows) { this.paintPluginLink(undefined); return; }
    const underline = this.pluginUnderline ?? document.createElement('span');
    if (!this.pluginUnderline) {
      underline.className = 'terminal-plugin-underline';
      underline.setAttribute('aria-hidden', 'true');
      screen.append(underline);
      this.pluginUnderline = underline;
    }
    underline.style.left = `${(start.x - 1) * 100 / cols}%`;
    underline.style.width = `${(end.x - start.x + 1) * 100 / cols}%`;
    underline.style.top = `calc(${line * 100 / rows}% - 2px)`;
    underline.hidden = false;
    screen.classList.add('terminal-plugin-link-active');
  }

  private bindPluginLinks(el: HTMLElement, screen: Element, signal: AbortSignal): void {
    const links = this.pluginLinks;
    if (!links) return;
    this.pluginScreen = screen;
    el.addEventListener('mousemove', (e) => {
      if (!links.enabled() || !(e.target instanceof Node) || !screen.contains(e.target)) { links.leave(); return; }
      const bounds = screen.getBoundingClientRect();
      const dx = e.clientX - bounds.left, dy = e.clientY - bounds.top;
      if (dx < 0 || dy < 0 || dx >= bounds.width || dy >= bounds.height) { links.leave(); return; }
      const column = Math.floor(dx * this.term.cols / bounds.width) + 1;
      const row = Math.floor(dy * this.term.rows / bounds.height) + this.term.buffer.active.viewportY + 1;
      links.move(row, column);
    }, { capture: true, signal });
    el.addEventListener('mousemove', links.endMove, { signal });
    el.addEventListener('mouseleave', links.leave, { signal });
    el.ownerDocument.addEventListener('visibilitychange', links.leave, { signal });
  }

  private activateLink = (e: MouseEvent, uri: string) => {
    if (this.untrackedLinkPress && e.button === 0 && linkModifier(e) && this.term.modes.mouseTrackingMode === 'none') {
      this.untrackedLinkPress = false;
      openLink(uri);
    }
  };

  // Both of xterm's providers give us an inclusive, one-based buffer range.
  private hoverLink = (_e: MouseEvent, uri: string, range: IBufferRange) => {
    const { type, viewportY } = this.term.buffer.active;
    this.hoveredLink = { uri, range, viewportY, buffer: type };
    // t-5244 F2571: the address shown is the one a Ctrl+click opens (`openLink`), as the browser reads it (a `\` is a `/`, a host is
    // in its punycode form), never the program's own spelling of it; a link that opens nothing shows nothing.
    this.hoverCb?.(safeLink(uri));
  };

  private leaveLink = () => {
    this.hoveredLink = undefined;
    this.hoverCb?.(undefined);
  };

  private hitsLink(e: MouseEvent, screen: Element, link: HoveredLink): boolean {
    if (this.hoveredLink !== link) return false;
    const { type, viewportY } = this.term.buffer.active;
    if (type !== link.buffer || viewportY !== link.viewportY) return false;
    const bounds = screen.getBoundingClientRect();
    const dx = e.clientX - bounds.left, dy = e.clientY - bounds.top;
    if (dx < 0 || dy < 0 || dx >= bounds.width || dy >= bounds.height) return false;
    const { cols, rows } = this.term;
    const x = Math.floor(dx * cols / bounds.width) + 1;
    const y = Math.floor(dy * rows / bounds.height) + viewportY + 1;
    const cell = y * cols + x;
    const { start, end } = link.range;
    return cell >= start.y * cols + start.x && cell <= end.y * cols + end.x;
  }

  private bindLinkPress(el: HTMLElement, screen: Element, signal: AbortSignal): void {
    const doc = el.ownerDocument;
    let press: AbortController | undefined;
    signal.addEventListener('abort', () => press?.abort(), { once: true });
    el.addEventListener('mousedown', (down) => {
      this.untrackedLinkPress = false;
      if (down.button !== 0 || down.buttons !== 1) return;
      press?.abort();
      if (!linkModifier(down) || !screen.contains(down.target as Node)) return;
      if (this.term.modes.mouseTrackingMode === 'none') {
        this.untrackedLinkPress = true;
        return;
      }
      const link = this.hoveredLink;
      if (!link || !this.hitsLink(down, screen, link) || !safeLink(link.uri)) return;

      // Once the viewer owns the press, xterm must receive neither half, even if the opening is cancelled.
      down.preventDefault();
      down.stopImmediatePropagation();
      press = new AbortController();
      const captured = press;
      const options = { capture: true, signal: captured.signal };
      let cancelled = false;
      const cancel = () => { cancelled = true; };
      const rendered = this.term.onRender(({ start, end }) => {
        const first = link.viewportY + start + 1;
        const last = link.viewportY + end + 1;
        if (first <= link.range.end.y && last >= link.range.start.y) cancel();
      });
      const scrolled = this.term.onScroll(cancel);
      captured.signal.addEventListener('abort', () => {
        rendered.dispose();
        scrolled.dispose();
        press = undefined;
      });
      doc.addEventListener('mousemove', (move) => {
        if (!(move.buttons & 1)) { captured.abort(); return; }
        if (el.contains(move.target as Node)) move.stopImmediatePropagation();
        if (Math.hypot(move.clientX - down.clientX, move.clientY - down.clientY) > 4) cancel();
      }, options);
      doc.addEventListener('mouseup', (up) => {
        if (up.button !== 0) return;
        captured.abort();
        if (!el.contains(up.target as Node)) return;
        up.preventDefault();
        up.stopImmediatePropagation();
        if (!cancelled && linkModifier(up) && this.hitsLink(up, screen, link)) openLink(link.uri);
      }, options);
      doc.addEventListener('keyup', (e) => {
        if (!e.ctrlKey && !e.metaKey) cancel();
      }, options);
      doc.addEventListener('pointercancel', () => captured.abort(), options);
      doc.defaultView?.addEventListener('blur', () => captured.abort(), { signal: captured.signal });
      this.term.focus();
    }, { capture: true, signal });
  }

  // t-6420 (agent-224): an explicit copy (the copy key, the terminal's right-click Copy, a menu's Copy) that the browser refuses is said
  // in the window's Copy refused notice, with the text to copy by hand (net/copyRefused.ts). Copy on select stays silent: it runs on
  // every selection, and the selection is still there to copy.
  private async copy(explicit: boolean): Promise<boolean> {
    const text = this.term.getSelection();
    if (!text) return false;
    if (explicit) return copyOrSay(text);
    try { await writeClipboardText(text); return true; } catch { return false; }
  }

  private scrollState() {
    const b = this.term.buffer.active;
    const atBottom = b.viewportY >= b.baseY;
    if (atBottom !== this.lastAtBottom) { this.lastAtBottom = atBottom; this.scrollCb?.(atBottom); }
  }

  private wheelState() {
    const screen = this.term.element?.querySelector('.xterm-screen');
    const cellHeight = screen && this.term.rows > 0 ? screen.getBoundingClientRect().height / this.term.rows : 16;
    return {
      altScreen: this.term.buffer.active.type === 'alternate',
      mouse: this.term.modes.mouseTrackingMode !== 'none',
      rows: this.term.rows,
      cellHeight,
    };
  }

  private apply(a: WheelAction, from?: WheelEvent) {
    if (a.kind === 'scroll') this.term.scrollLines(a.lines);
    else if (a.kind === 'arrows') {
      const arrow = `${this.term.modes.applicationCursorKeysMode ? '\x1bO' : '\x1b['}${a.up ? 'A' : 'B'}`;
      this.term.input(arrow.repeat(a.count), false);
    } else if (a.kind === 'reports' && from) this.reportWheel(a.count, a.up, from);
  }

  // Wheel events this terminal made itself (`reportWheel`): `onWheel` lets them through to xterm.js untouched.
  private readonly ownWheel = new WeakSet<Event>();

  // The program gets `count` wheel reports at the pointer: xterm.js sends one report for each wheel event of one line, in the encoding
  // the program asked for (SGR, SGR pixels, urxvt through mouse.ts, or the classic one), so it is handed that many, made from `from`.
  private reportWheel(count: number, up: boolean, from: WheelEvent | Touch) {
    const target = from.target ?? this.term.element;
    if (!target) return;
    for (let i = 0; i < count; i++) {
      const step = new WheelEvent('wheel', {
        deltaY: up ? -1 : 1, deltaMode: WheelEvent.DOM_DELTA_LINE, clientX: from.clientX, clientY: from.clientY,
        screenX: from.screenX, screenY: from.screenY, altKey: 'altKey' in from && from.altKey, metaKey: 'metaKey' in from && from.metaKey, bubbles: true, cancelable: true,
      });
      this.ownWheel.add(step);
      target.dispatchEvent(step);
    }
  }

  // Every wheel event over the terminal is decided here (wheel.ts) before xterm.js or its scroll bar see it: the scroll bar counts a notch
  // by the legacy `wheelDeltaY / 120`, which is 2.5 in Firefox and WebKit (7 history lines a notch there, 3 in Chromium), and xterm.js
  // asks a custom wheel handler only when its scroll bar did not take the event. Left to xterm.js: a notch's report for a program that has
  // the mouse (a trackpad's are handed to it a line at a time, `reportWheel`), and a trackpad's pixels over the main screen (its scroll
  // bar scrolls them smoothly). Ctrl+wheel and a pinch are the browser's
  // (zoom): xterm.js would cancel them.
  private onWheel(e: WheelEvent): void {
    if (this.ownWheel.has(e)) return;
    const a = this.wheel.decide(e, this.wheelState());
    if (a.kind === 'pass') return;
    e.stopPropagation();
    if (a.kind === 'browser') return;
    this.apply(a, e);
    // Nothing else may act on it: the terminal's own scroll bar would scroll by its own measure as well.
    e.preventDefault();
  }

  private onKey(e: KeyboardEvent): boolean {
    if (e.type !== 'keydown') return true;
    const sc = shortcut(e, MAC);
    if (sc === 'copy') {
      if (this.term.hasSelection()) { void this.copy(true); e.preventDefault(); return false; }
      // Nothing selected: Ctrl+Shift+C does nothing (the browser would open its inspector); Cmd+C is left to the browser.
      if (MAC) return true;
      e.preventDefault();
      return false;
    }
    if (sc === 'find') { e.preventDefault(); this.findCb?.(); return false; }
    // The handler runs for keys at xterm's own text field; `focused` says so again, so a key meant for the page is never taken.
    const ta = this.term.textarea;
    const focused = ta !== undefined && ta.ownerDocument.activeElement === ta;
    // Alt+V in a pane that takes images (ADR-0199 step 4): an image on the clipboard goes as a pasted one; otherwise the program gets the
    // key's own bytes, once the clipboard has answered or ALT_IMAGE_WAIT_MS has passed (a late answer is dropped). Only the first press:
    // a held key's repeats are the terminal's own, as before. Only at the terminal itself, since it reads the person's clipboard.
    const passed = altImageKey(e, MAC);
    const take = this.imagePasteCb;
    const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
    const read = typeof clipboard?.read === 'function';
    if (passed !== undefined && !e.repeat && focused && take && this.imageKeyTakes?.() && (read || inDesktopApp())) {
      e.preventDefault();
      const signal = this.listeners.signal;
      let answered = false;
      const answer = (image: ClipboardImage | undefined) => {
        if (answered || signal.aborted) return;
        answered = true;
        clearTimeout(timer);
        if (image && this.imagePasteCb === take && this.imageKeyTakes?.()) take(image.files, image.refused);
        else this.term.input(passed, true);
      };
      const timer = setTimeout(() => answer(undefined), ALT_IMAGE_WAIT_MS);
      // ADR-0204: where the webview refuses the page's read, the Linux desktop app reads the image.
      void (read ? clipboardImages(clipboard).then((files) => files && { files, refused: [] }, () => shellClipboardImage()) : shellClipboardImage()).then(answer);
      return false;
    }
    const bytes = terminalKey(e, { mac: MAC, enhanced: this.keys.enhanced, focused });
    if (bytes !== undefined) { e.preventDefault(); this.term.input(bytes, true); return false; }
    return true;
  }

  private repaint = () => {
    this.term.options.theme = theme();
    this.scheme.repainted();
    // Matches on show take the new theme's colours: drawn again and found again from the current match, as the addon itself does when
    // the screen changes (an incremental findPrevious keeps the current match in place).
    if (this.findText) {
      this.searchAddon.clearDecorations();
      this.searchAddon.findPrevious(this.findText, { decorations: searchColors(), incremental: true });
    }
    const font = terminalFontFamily(token('--font-mono'));
    if (font !== this.term.options.fontFamily) this.term.options.fontFamily = font;
  };

  setFontSize(px: number): void {
    this.term.options.fontSize = px;
  }

  setPrefs(p: TerminalPrefs): void {
    this.copyOnSelect = p.copyOnSelect;
    this.useGpu(p.gpu);
    const o = this.term.options;
    if (o.lineHeight !== p.lineHeight) o.lineHeight = p.lineHeight;
    if (o.scrollback !== p.scrollback) o.scrollback = p.scrollback;
    const contrast = p.readable ? 4 : 1;
    if (o.minimumContrastRatio !== contrast) o.minimumContrastRatio = contrast;
  }

  private gl: WebglAddon | undefined;
  private gpu = false;

  mount(el: HTMLElement): void {
    this.term.open(el);
    // xterm sets its input name only on open. Keep a live terminal named when another tab changes the language.
    const nameInput = () => this.term.textarea?.setAttribute('aria-label', t('terminal-input-label'));
    nameInput();
    this.listeners.signal.addEventListener('abort', subscribeLanguage(nameInput), { once: true });
    this.useGpu(this.gpu);
    const signal = this.listeners.signal;
    // A measuring script (scripts/perf-panes.mjs) that defines `window.__agoraTerminals` as a Map before the page loads gets each
    // terminal under its element, so it can read what a terminal drawn by the graphics card shows (that drawing puts no text in the
    // page). Without such a Map nothing is kept.
    const watched = (window as { __agoraTerminals?: unknown }).__agoraTerminals;
    const element = this.term.element;
    if (watched instanceof Map && element) {
      watched.set(element, this.term);
      signal.addEventListener('abort', () => watched.delete(element), { once: true });
    }
    const screen = this.term.element?.querySelector('.xterm-screen');
    if (screen) {
      this.bindLinkPress(el, screen, signal);
      this.bindPluginLinks(el, screen, signal);
    }
    // xterm handles paste on both its textarea and its outer element (including the native menu and Linux middle click). Capture
    // them at the host before either handler runs, through the same cleaning and confirmation as the touch key bar.
    el.addEventListener('paste', (e) => {
      const text = e.clipboardData?.getData('text/plain');
      // Missing text (an image paste, for example) is blocked too, so no alternate xterm handler can bypass the gate.
      e.preventDefault();
      e.stopImmediatePropagation();
      // An image with no text (a screenshot, ADR-0199): the pane uploads it and types its path, when it takes images. Text always wins.
      const files = e.clipboardData?.files;
      if (!text && files && files.length > 0 && this.imagePasteCb) { this.imagePasteCb(Array.from(files)); return; }
      if (text !== undefined) this.paste(text);
    }, { capture: true, signal });
    el.addEventListener('wheel', (e) => this.onWheel(e), { capture: true, passive: false, signal });
    // t-5511 (terminal-fidelity.md): a right click never opens the browser's menu over a terminal. While the program takes the mouse, a
    // plain right click is its button 2 (reported on the press) and opens nothing; Shift+right click, or any right click otherwise, opens
    // the terminal's own menu. A pane's menu around it sees the event handled and stays shut.
    el.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      const pointer = e.button === 2 && (e.clientX !== 0 || e.clientY !== 0);
      if (pointer && !e.shiftKey && this.term.modes.mouseTrackingMode !== 'none') return;
      const r = el.getBoundingClientRect();
      this.menuCb?.(pointer ? e.clientX : r.left, pointer ? e.clientY : r.top, this.term.hasSelection(), this.term.textarea);
    }, { signal });
    el.addEventListener('keydown', (e) => {
      if (e.target !== this.term.textarea || !this.menuCb || !isContextMenuKey(e)) return;
      e.preventDefault();
      e.stopPropagation();
      const bounds = el.getBoundingClientRect();
      this.menuCb(bounds.left, bounds.top, this.term.hasSelection(), this.term.textarea);
    }, { capture: true, signal });
    el.addEventListener('touchstart', (e) => {
      const point = e.touches[0];
      if (point && e.touches.length === 1) this.touch.start(point.clientY, point.clientX, this.term.modes.mouseTrackingMode !== 'none');
      else this.touch.end();
    }, { passive: true, signal });
    el.addEventListener('touchmove', (e) => {
      const point = e.touches[0];
      if (!point || e.touches.length !== 1) return;
      const action = this.touch.move(point.clientY, this.wheelState(), point.clientX);
      if (action.kind === 'reports') {
        if (this.touchFrame === undefined) {
          this.touchFrame = requestAnimationFrame(() => {
            this.touchFrame = undefined;
            this.touch.nextFrame();
          });
        }
        this.reportWheel(action.count, action.up, point);
      } else this.apply(action);
      if (e.cancelable) e.preventDefault();
    }, { passive: false, signal });
    el.addEventListener('touchend', () => this.touch.end(), { passive: true, signal });
    el.addEventListener('touchcancel', () => this.touch.end(), { passive: true, signal });
  }

  // The graphics-card renderer draws box-drawing, block and Powerline characters itself, exactly to the cell, so they join; the page's
  // own text drawing cannot (a font's glyphs are never the whole cell). Where it cannot start, or the browser takes its context away
  // (browsers allow about sixteen per page), the terminal keeps the page's drawing.
  // Whenever the page's drawing is (again) the one in use, its character widths are measured at once (widthCache.ts, t-10970).
  private useGpu(on: boolean) {
    this.gpu = on;
    if (!this.term.element) return;
    if (!on) { this.gl?.dispose(); this.gl = undefined; keepWidthsMeasured(this.term); return; }
    if (this.gl) return;
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => { if (this.gl === gl) this.dropGpu(); });
      this.term.loadAddon(gl);
      this.gl = gl;
      this.checkGpu();
    } catch { this.gl = undefined; keepWidthsMeasured(this.term); }
  }

  // The page can use a different cell in exactly the same box. Neither fallback changes the user's preferences.
  private dropGpu() {
    if (this.listeners.signal.aborted) return;
    this.useGpu(false);
    this.cellChanged?.();
  }

  // A graphics-card canvas that is not as many device pixels wide as the page shows it (a browser or a driver that does not scale
  // it for this screen) would draw nothing or a blur: the terminal then goes back to the page's drawing. Checked 250 ms after the
  // renderer starts and after each resize; a browser that settles later is not caught, and the pane then shows the page's drawing only
  // after the next resize. This is why the renderer is opt-in (prefs.ts).
  private checkGpu() {
    window.setTimeout(() => {
      const canvas = this.gl && this.term.element?.querySelector<HTMLCanvasElement>('.xterm-screen canvas:not(.xterm-link-layer)');
      if (!canvas) return;
      const want = canvas.getBoundingClientRect().width * window.devicePixelRatio;
      if (want > 0 && canvas.width < want * 0.9) this.dropGpu();
    }, 250);
  }

  // `done` runs once xterm has parsed the bytes (ADR-0139: the window pays the hub for them then).
  write(bytes: Uint8Array, done?: () => void): void {
    this.term.write(bytes, done);
  }

  reset(snapshot: Uint8Array, history?: Uint8Array): void {
    // The snapshot clears the screen and draws every row itself, so nothing is reset first: a reset (a clear, then the repaint a moment
    // later) is painted as an empty screen between the two, on every reconnect. Synchronized output (mode 2026) makes the whole repaint
    // one paint. History (kind 4, ADR-0100), when the window asked for it, goes into the same write, just before the snapshot: it fills
    // the scrollback and leaves the screen clear for the snapshot, so a reload paints once, at the size both were made for (the window
    // took it before calling this, frames.ts). Without it (a reconnect, falling behind) the history this window gathered stays. A
    // current node's repaint sets every mode it tracks (ADR-0100 decision 3); an older node's sets none, and then the modes learned from
    // the stream stay.
    const head = new TextEncoder().encode('\x1b[?2026h');
    const tail = new TextEncoder().encode('\x1b[?2026l');
    const past = history ?? new Uint8Array();
    const all = new Uint8Array(head.length + past.length + snapshot.length + tail.length);
    let at = 0;
    for (const part of [head, past, snapshot, tail]) { all.set(part, at); at += part.length; }
    this.term.write(all);
  }

  rebuild(snapshot: Uint8Array, history: Uint8Array): void {
    // A full reset empties the scrollback, so the replay is not written on top of the lines it already holds (t-8862 fix).
    this.term.reset();
    this.reset(snapshot, history);
  }

  historyTail(n: number): string[] {
    const buffer = this.term.buffer.normal;
    const out: string[] = [];
    let line = '';
    for (let y = Math.max(0, buffer.length - this.term.rows) - 1; y >= 0 && out.length < n; y--) {
      const row = buffer.getLine(y);
      line = (row?.translateToString(true) ?? '') + line;
      if (row?.isWrapped) continue;
      const text = line.trimEnd();
      if (text !== '') out.unshift(text);
      line = '';
    }
    return out;
  }

  resize(cols: number, rows: number): void {
    if (cols !== this.term.cols || rows !== this.term.rows) this.term.resize(cols, rows);
  }

  // ADR-0100 Amendment B: the lines in this terminal's scrollback (xterm counts the screen in `normal.length`, so it is taken out), as
  // the program wrote them: a row that only continues a wrapped line is not a line of its own, as the node's replay counts them
  // (`countLines`). Counting rows instead made a narrow pane hold "more" than any replay, so it was never rebuilt (t-8862 fix).
  historyLines(): number {
    const buffer = this.term.buffer.normal;
    const end = Math.max(0, buffer.length - this.term.rows);
    let lines = 0;
    for (let y = 0; y < end; y++) if (!buffer.getLine(y)?.isWrapped) lines++;
    return lines;
  }

  cursorHigh(): boolean {
    return this.term.buffer.active.cursorY < this.term.rows / 2;
  }

  measure(): { cols: number; rows: number } | undefined {
    return fitOf(this.term);
  }

  onInput(cb: (data: string, binary?: boolean) => void): void {
    this.term.onData((d) => cb(d));
    // The older mouse encodings (X10, and urxvt as mouse.ts writes it) arrive as bytes, not text: each char is one byte as it is.
    this.term.onBinary((s) => cb(s, true));
  }

  paste(text: string, send?: (data: string) => void): void {
    this.pasteGate.paste(text, this.term.modes.bracketedPasteMode, (clean) => {
      if (!send) { this.term.paste(clean); return; }
      // Match xterm's user paste encoding while allowing a strict, one-shot input request.
      const normalized = clean.replace(/\r?\n/g, '\r');
      send(this.term.modes.bracketedPasteMode && !this.term.options.ignoreBracketedPasteMode
        ? `\x1b[200~${normalized}\x1b[201~` : normalized);
    }, this.pasteCb);
  }

  onPasteConfirm(cb: PasteConfirm): void { this.pasteCb = cb; }

  /** ADR-0199: where a pasted image goes (the pane's upload); undefined: an image paste does nothing, as before. */
  onImagePaste(cb: TakeImages | undefined, takes?: () => boolean): void { this.imagePasteCb = cb; this.imageKeyTakes = takes; }

  applicationCursor(): boolean {
    return this.term.modes.applicationCursorKeysMode;
  }

  focus(): void {
    this.term.focus();
  }

  onScrollState(cb: (atBottom: boolean) => void): void { this.scrollCb = cb; }
  scrollToBottom(): void { this.term.scrollToBottom(); }
  onClipboardOffer(cb: (text: string) => void): void { this.clipboardCb = cb; }
  copySelection(): boolean { if (!this.term.hasSelection()) return false; void this.copy(true); return true; }
  onBell(cb: () => void): void { this.term.onBell(cb); }
  onLinkHover(cb: (url: string | undefined) => void): void { this.hoverCb = cb; }
  onFindRequest(cb: () => void): void { this.findCb = cb; }
  onMenuRequest(cb: (x: number, y: number, selected: boolean, opener: HTMLElement | undefined) => void): void { this.menuCb = cb; }
  selectAll(): void { this.term.selectAll(); }

  find(text: string, backwards: boolean): boolean {
    this.findText = text || undefined;
    if (!text) { this.searchAddon.clearDecorations(); return false; }
    const opts = { decorations: searchColors(), incremental: false };
    return backwards ? this.searchAddon.findPrevious(text, opts) : this.searchAddon.findNext(text, opts);
  }

  clearFind(): void {
    this.findText = undefined;
    this.searchAddon.clearDecorations();
  }

  dispose(): void {
    if (this.touchFrame !== undefined) cancelAnimationFrame(this.touchFrame);
    this.pasteGate.dispose();
    window.removeEventListener('agora-theme', this.repaint);
    this.listeners.abort();
    this.pluginLinks?.leave();
    this.term.dispose();
  }
}
