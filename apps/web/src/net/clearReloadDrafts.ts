// Before the window loads, the sign-in screen only has the tab's stored drafts to forget.
export const KEY = 'agora.reloadDrafts.v1';
export const OWNER = KEY + '.owner';

// Once loaded, the window resets its in-memory drafts first and notifies readers after storage is clear.
type Reset = () => () => void;
let reset: Reset | undefined;
export function registerDraftReset(fn: Reset): void { reset = fn; }

export function clearReloadDrafts(): void {
  const notify = reset?.();
  try { sessionStorage.removeItem(KEY); sessionStorage.removeItem(OWNER); } catch { /* Storage is unavailable. */ }
  notify?.();
}
