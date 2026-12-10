// A deliberate Reload from the update notice keeps only the open composers' drafts, in this tab.
const KEY = 'agora.reloadDrafts.v1';
export const draftBusy = Symbol('draftBusy');
const open = new Map<string, () => object | typeof draftBusy | undefined>();

export function registerReloadDraft(key: string, read: () => object | typeof draftBusy | undefined): () => void {
  open.set(key, read);
  return () => { if (open.get(key) === read) open.delete(key); };
}

function stored(): Record<string, unknown> {
  const value: unknown = JSON.parse(sessionStorage.getItem(KEY) ?? '{}');
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

export function saveReloadDrafts(): 'busy' | 'unavailable' | undefined {
  const entries = [...open].map(([key, read]) => [key, read()] as const);
  if (entries.some(([, value]) => value === draftBusy)) return 'busy';
  if (!entries.some(([, value]) => value !== undefined)) return;
  try {
    const next = Object.assign(Object.create(null), stored());
    for (const [key, value] of entries) next[key] = value;
    sessionStorage.setItem(KEY, JSON.stringify(next));
  } catch { return 'unavailable'; }
}

export function takeReloadDraft(key: string): unknown {
  try {
    const drafts = stored();
    if (!Object.hasOwn(drafts, key)) return;
    const value = drafts[key];
    delete drafts[key];
    if (Object.keys(drafts).length === 0) sessionStorage.removeItem(KEY);
    else sessionStorage.setItem(KEY, JSON.stringify(drafts));
    return value;
  } catch { return; }
}

export function clearReloadDrafts(): void {
  try { sessionStorage.removeItem(KEY); } catch { /* Storage is unavailable. */ }
}
