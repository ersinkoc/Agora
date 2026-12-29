import type { MouseEvent } from 'react';

/** Use the window's navigation on an ordinary press, keeping native link behavior for another tab or window. */
export function openPlaceLink(event: MouseEvent, open?: () => void): void {
  if (!open || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  open();
}
