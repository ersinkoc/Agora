// ADR-0048 Amendment C (t-967): in the desktop app the page's zoom keys ask the shell to zoom (`page_zoom`), because a native Ctrl
// accelerator would take Ctrl+- (undo) from terminal programs. Windows and Linux: Ctrl+=, Ctrl+- and Ctrl+0 (and the keypad's +, - and 0)
// while no terminal has the keyboard. macOS: ⌘+Shift+= anywhere (no ⌘ key reaches a terminal program); ⌘=, ⌘- and ⌘0 stay the menu's
// native accelerators. Outside the app nothing listens: a browser zooms on its own.
import { whereOf } from '../keys/registry';
import { shellInvoke } from './desktopNotify';

export type ZoomStep = 'in' | 'out' | 'reset';

/** The parts of a key event the zoom keys read. */
export interface ZoomKey {
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

const STEPS: Record<string, ZoomStep> = {
  Equal: 'in',
  NumpadAdd: 'in',
  Minus: 'out',
  NumpadSubtract: 'out',
  Digit0: 'reset',
  Numpad0: 'reset',
};

/**
 * The zoom step a key asks for, or nothing. `inTerminal`: a terminal has the keyboard. Read from the physical key (`code`), so the
 * keyboard layout's own characters do not matter.
 */
export function zoomStep(e: ZoomKey, mac: boolean, inTerminal: boolean): ZoomStep | undefined {
  if (e.altKey) return undefined;
  if (mac) {
    // Only the alias the native menu cannot carry: ⌘+Shift+= (shown as ⌘+ by other apps).
    return e.metaKey && !e.ctrlKey && e.shiftKey && (e.code === 'Equal' || e.code === 'NumpadAdd') ? 'in' : undefined;
  }
  if (inTerminal || !e.ctrlKey || e.metaKey) return undefined;
  const step = STEPS[e.code];
  // Shift is allowed only on the zoom-in key (Ctrl++ is Ctrl+Shift+= on most layouts); Ctrl+Shift+- and Ctrl+Shift+0 stay free.
  if (e.shiftKey && step !== 'in') return undefined;
  return step;
}

/** Starts listening for the zoom keys inside the desktop app; returns how to stop. Does nothing in a browser. */
export function installDesktopZoom(
  mac: boolean,
  w: (Pick<Window, 'addEventListener' | 'removeEventListener'> & object) | undefined = typeof window !== 'undefined' ? window : undefined,
): () => void {
  const invoke = shellInvoke(w);
  if (!w || !invoke) return () => {};
  const on = (e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    const step = zoomStep(e, mac, whereOf(e.target) === 'terminal');
    if (!step) return;
    e.preventDefault();
    // `refused` (an app older than the command, or not the hub's page) and `busy` (a held key faster than the shell takes steps) need
    // no word: the window just does not zoom on that press.
    invoke('page_zoom', { step }).catch(() => {});
  };
  w.addEventListener('keydown', on);
  return () => w.removeEventListener('keydown', on);
}
