// What has the keyboard. Its own module (t-6575), so the window's entry reads it for the zoom keys without the key registry.

/** What has the keyboard: a terminal (its program gets the keys), a text field, or anything else. */
export type Where = 'terminal' | 'text' | 'other';

export function whereOf(target: EventTarget | null | undefined): Where {
  const el = target as Element | null | undefined;
  if (!el || typeof el.closest !== 'function') return 'other';
  if (el.closest('.xterm')) return 'terminal';
  if (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || (el as HTMLElement).isContentEditable) return 'text';
  const role = el.getAttribute('role');
  return role === 'textbox' || role === 'searchbox' || role === 'combobox' ? 'text' : 'other';
}
