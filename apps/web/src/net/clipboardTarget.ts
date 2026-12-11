export type ClipboardPaste = (text: string, refused: () => void) => boolean;
type Paste = ClipboardPaste;
const targets = new WeakMap<Element, Paste>();

/** t-6188: what a paste target is, for the Clipboard tab's "Paste into …" and for where a copy was made. */
export interface TargetAbout {
  /** The pane's name as the person reads it (an agent's name). */
  readonly label: string;
  readonly machine?: string;
  readonly kind: 'terminal' | 'draft';
}

const abouts = new WeakMap<Element, TargetAbout>();
// The labelled targets now on the page, in the order they were registered, and the one the person focused last.
const known = new Set<Element>();
let last: Element | undefined;
const listeners = new Set<() => void>();
let version = 0;
const changed = () => { version++; for (const listener of [...listeners]) listener(); };
let listening = false;

function listen() {
  if (listening || typeof document === 'undefined') return;
  listening = true;
  document.addEventListener('focusin', (event) => {
    const element = targetOf(event.target instanceof Element ? event.target : null);
    if (element && element !== last && abouts.has(element)) { last = element; changed(); }
  }, true);
}

/** Register only surfaces that already accept user text. `about` names it for the Clipboard tab (t-6188). */
export function registerClipboardTarget(element: Element, paste: Paste, about?: TargetAbout): () => void {
  targets.set(element, paste);
  if (about) {
    abouts.set(element, about);
    known.add(element);
    listen();
    changed();
  }
  return () => {
    if (targets.get(element) !== paste) return;
    targets.delete(element);
    if (known.delete(element)) {
      abouts.delete(element);
      if (last === element) last = undefined;
      changed();
    }
  };
}

/** The registered target `node` is in, if any. */
function targetOf(node: Element | null): Element | undefined {
  for (let element = node; element; element = element.parentElement) {
    if (targets.has(element)) return element;
  }
}

// The paste a target takes at the moment of the paste: still on the page, shown, and still the same registration (ADR-0164 decision 2).
function checked(target: Element, paste: Paste): Paste {
  return (text, refused) => target.isConnected && target.getClientRects().length > 0
    && targets.get(target) === paste && paste(text, refused);
}

export function focusedClipboardTarget(): Paste | undefined {
  const target = targetOf(document.activeElement);
  const paste = target && targets.get(target);
  return target && paste ? checked(target, paste) : undefined;
}

/** Where a copy made now comes from: the labelled target the focus is in (a terminal or an agent's draft). */
export function copiedFrom(): { source: string; machine?: string } | undefined {
  if (typeof document === 'undefined') return undefined;
  const about = abouts.get(targetOf(document.activeElement) ?? document.body);
  return about ? { source: about.label, machine: about.machine } : undefined;
}

export interface PasteTarget extends TargetAbout {
  /** Its identity (the element it was registered on). */
  readonly key: object;
  /** The one the person focused last: a row's own Paste goes there. */
  readonly last: boolean;
  /** Pastes `text` there through the target's own path, then puts the focus there; false when it is gone or refuses now. */
  readonly paste: Paste;
}

/** The labelled targets shown now, the last focused first. */
export function pasteTargets(): PasteTarget[] {
  const shown = [...known].filter((element) => element.isConnected && element.getClientRects().length > 0);
  shown.sort((a, b) => Number(b === last) - Number(a === last));
  return shown.flatMap((element) => {
    const about = abouts.get(element);
    const paste = targets.get(element);
    if (!about || !paste) return [];
    const run = checked(element, paste);
    return [{ ...about, key: element, last: element === last, paste: (text, refused) => {
      if (!run(text, refused)) return false;
      const focusable = element instanceof HTMLTextAreaElement ? element : element.querySelector<HTMLElement>('textarea') ?? element;
      if (focusable instanceof HTMLElement) focusable.focus({ preventScroll: true });
      return true;
    } }];
  });
}

/** For a view of the targets: called when one is added or removed or the last focused one changes. */
export function subscribeTargets(listener: () => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}
export const targetsVersion = (): number => version;
