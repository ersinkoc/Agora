export type ClipboardPaste = (text: string, refused: () => void) => boolean;
type Paste = ClipboardPaste;
const targets = new WeakMap<Element, Paste>();

/** Register only surfaces that already accept user text. */
export function registerClipboardTarget(element: Element, paste: Paste): () => void {
  targets.set(element, paste);
  return () => { if (targets.get(element) === paste) targets.delete(element); };
}

export function focusedClipboardTarget(): Paste | undefined {
  for (let element = document.activeElement; element; element = element.parentElement) {
    const paste = targets.get(element);
    if (!paste) continue;
    const target = element;
    return (text, refused) => target.isConnected && target.getClientRects().length > 0
      && targets.get(target) === paste && paste(text, refused);
  }
}
