// ADR-0147 Amendment A point 5 (t-2314): the agent Team chat is narrowed to after a click on its unread chip. One value for the whole
// window, so every Team chat it draws (the side panel, a layout panel, the phone) shows the same rows; it lives until the person shows
// all again or the window reloads, and is never stored.
import { useSyncExternalStore } from 'react';

let focus: string | undefined;
const listeners = new Set<() => void>();

/** Narrow Team chat to the messages written to agent `id`, or show them all again (`undefined`). */
export function setChatFocus(id: string | undefined): void {
  if (focus === id) return;
  focus = id;
  for (const l of listeners) l();
}

export function chatFocus(): string | undefined {
  return focus;
}

function subscribe(l: () => void): () => void {
  listeners.add(l);
  return () => { listeners.delete(l); };
}

/** The agent Team chat is narrowed to, if any. */
export function useChatFocus(): string | undefined {
  return useSyncExternalStore(subscribe, chatFocus, chatFocus);
}
