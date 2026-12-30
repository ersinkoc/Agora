// A storage event can arrive after this window has already made its own edit. Check the latest bytes
// before editing or syncing as well as on the event. Ordinary renders keep their cached snapshot.
type Reader = Pick<Storage, 'getItem'>;
type Writer = Pick<Storage, 'setItem' | 'removeItem'>;
export type TabOwner = { tagChanged(): void; status(): string };

export function tabList(key: string) {
  let last: string | null | undefined;
  let sync: TabOwner | undefined;
  const allowed = () => {
    sync?.tagChanged();
    return sync?.status() !== 'paused';
  };
  return {
    watch(owner: TabOwner, refresh?: () => void) {
      sync = owner;
      if (refresh) window.addEventListener('storage', e => { if (e.key === key) refresh(); });
    },
    read(kv: Reader | undefined) {
      if (sync?.status() === 'paused') return;
      try { last = kv?.getItem(key); } catch { last = undefined; }
      return last;
    },
    changed(kv: Reader | undefined) {
      if (!kv || !allowed()) return;
      try {
        const raw = kv.getItem(key);
        if (raw !== last) return (last = raw);
      } catch { /* holds for this visit */ }
    },
    write(kv: Writer | undefined, text: string | null) {
      if (!kv || !allowed()) return;
      try {
        if (text === null) kv.removeItem(key);
        else kv.setItem(key, text);
        last = text;
      } catch { /* holds for this visit */ }
    },
  };
}
