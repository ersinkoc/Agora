import { useState, type FocusEvent, type MouseEvent } from 'react';
import { visible } from '../net/hidden';

// F2540 (t-5210): a link in a conversation says where it goes, as a terminal's does (docs/ux/terminal-fidelity.md): while the pointer is
// over it or it has the keyboard's focus, the address it opens is shown at the bottom edge of the conversation, in the terminal's own
// hint (`.terminal-link`). The desktop app has no status bar of its own, so without this nothing would show it there. The handlers go on
// the conversation's scrolling element; only the links ChatEntry draws (`data-chat-link`) count.
export function useLinkHint() {
  const [target, setTarget] = useState<string | undefined>(undefined);
  const linkOf = (e: { target: EventTarget | null }) => (e.target instanceof Element ? e.target.closest('a[data-chat-link]')?.getAttribute('href') ?? undefined : undefined);
  const on = {
    onMouseOver: (e: MouseEvent) => setTarget(linkOf(e)),
    onMouseLeave: () => setTarget(undefined),
    onFocus: (e: FocusEvent) => setTarget(linkOf(e)),
    onBlur: () => setTarget(undefined),
  };
  const hint = target === undefined ? null : <p className="terminal-link chat-link-hint" dir="ltr" data-link-hint>{visible(target)}</p>;
  return { on, hint };
}
