import { STOP_AFTER_RATE, type PresentationError, type PresentationText, type StatusSegment } from './protocol';

const STATUS_INTERVAL = 1000;
const NOTICE_LIFETIME = 6000;
const NOTICE_INTERVAL = 30_000;
const REPEAT_INTERVAL = 300_000;
const HOUR = 3_600_000;
const MAX_HOURLY_NOTICES = 10;
const MAX_WAITING_NOTICES = 3;
const MUTE_KEY = 'agora.plugins.notice-mutes.v1';
const ORDER_KEY = 'agora.plugins.presentation-order.v1';

export type PluginNotice = PresentationText & { id: string; at: number };
type Status = { last: number; pending?: StatusSegment | null; timer?: ReturnType<typeof setTimeout> };
type Rate = { sent: { at: number; text: string }[]; over: number };
type Snapshot = { status: ReadonlyMap<string, StatusSegment>; notice?: PluginNotice; muted: ReadonlySet<string>; order: readonly string[] };
type Host = {
  statuses: ReadonlySet<string>;
  notices: ReadonlySet<string>;
  allowed: ReadonlySet<string>;
  availability: () => 'busy' | 'unavailable' | undefined;
};

function readIds(key: string): string[] {
  return storedIds(key) ?? [];
}

// What another window of this browser may have changed meanwhile: a mute or a move starts from what is stored now, never from the copy
// this window loaded (F519015's shape). Undefined when the storage cannot be read: then this window's own copy, as also while this
// window's own writes are not being kept (a full or refused storage), so its earlier choices hold for the visit.
function storedIds(key: string): string[] | undefined {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
    return Array.isArray(stored) ? stored.filter((v): v is string => typeof v === 'string') : [];
  } catch {
    return undefined;
  }
}

export function presentationOrder<T>(items: readonly T[], order: readonly string[], idOf: (item: T) => string): T[] {
  const rank = new Map(order.map((id, i) => [id, i]));
  return [...items].sort((a, b) => (rank.get(idOf(a)) ?? order.length) - (rank.get(idOf(b)) ?? order.length));
}

export function createPresentation(now = Date.now, muted = new Set(readIds(MUTE_KEY)), order = readIds(ORDER_KEY)) {
  const listeners = new Set<() => void>();
  const statusRates = new Map<string, Status>();
  const noticeRates = new Map<string, Rate>();
  let host: Host | undefined;
  let snapshot: Snapshot = { status: new Map(), muted, order };
  // Whether this window's last write of each was kept: while not, the next choice starts from this window's own copy.
  let mutesKept = true;
  let orderKept = true;
  let waiting: PluginNotice[] = [];
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  const set = (next: Snapshot) => { snapshot = next; for (const listener of listeners) listener(); };

  function show(notice?: PluginNotice) {
    clearTimeout(noticeTimer);
    if (snapshot.notice !== notice) set({ ...snapshot, notice });
    noticeTimer = notice ? setTimeout(next, NOTICE_LIFETIME) : undefined;
  }

  function next() {
    if (!host || host.availability()) {
      waiting = [];
      show();
      return;
    }
    const time = now();
    let notice = waiting.shift();
    while (notice && (time - notice.at >= NOTICE_INTERVAL || !host.notices.has(notice.id) || snapshot.muted.has(notice.id))) notice = waiting.shift();
    show(notice);
  }

  function clearStatus(id: string) {
    const rate = statusRates.get(id);
    if (rate) clearTimeout(rate.timer);
    statusRates.delete(id);
    if (!snapshot.status.has(id)) return;
    const status = new Map(snapshot.status);
    status.delete(id);
    set({ ...snapshot, status });
  }

  function forgetOutput(id: string) {
    clearStatus(id);
    waiting = waiting.filter((notice) => notice.id !== id);
    if (snapshot.notice?.id === id) next();
  }

  function sync() {
    if (snapshot.notice && (!host || host.availability())) next();
  }

  function acceptStatus(id: string, value: StatusSegment | null): PresentationError | undefined {
    if (!host?.statuses.has(id)) return 'unavailable';
    const time = now();
    const rate = statusRates.get(id) ?? { last: -Infinity };
    statusRates.set(id, rate);
    const put = (latest: StatusSegment | null) => {
      rate.last = now();
      const status = new Map(snapshot.status);
      if (latest) status.set(id, latest);
      else if (!status.delete(id)) return;
      set({ ...snapshot, status });
    };
    if (time - rate.last >= STATUS_INTERVAL) {
      clearTimeout(rate.timer);
      rate.timer = undefined;
      put(value);
    } else {
      rate.pending = value;
      rate.timer ??= setTimeout(() => {
        rate.timer = undefined;
        const latest = rate.pending;
        rate.pending = undefined;
        if (latest !== undefined && host?.statuses.has(id)) put(latest);
      }, STATUS_INTERVAL - (time - rate.last));
    }
  }

  function acceptNotice(id: string, value: PresentationText): { error?: PresentationError; stop?: boolean } {
    if (!host?.notices.has(id) || snapshot.muted.has(id)) return { error: 'unavailable' };
    const unavailable = host.availability();
    if (unavailable) return { error: unavailable };
    const time = now();
    const rate = noticeRates.get(id) ?? { sent: [], over: 0 };
    noticeRates.set(id, rate);
    rate.sent = rate.sent.filter((item) => time - item.at < HOUR);
    if (rate.sent.some((item) => item.text === value.text && time - item.at < REPEAT_INTERVAL)) return {};
    if (rate.sent.length >= MAX_HOURLY_NOTICES || (rate.sent.length > 0 && time - rate.sent.at(-1)!.at < NOTICE_INTERVAL)) {
      return { error: 'too-fast', stop: ++rate.over >= STOP_AFTER_RATE };
    }
    waiting = waiting.filter((item) => time - item.at < NOTICE_INTERVAL);
    const active = snapshot.notice;
    const queued = waiting.findIndex((item) => item.id === id);
    if (active && active.id !== id && queued < 0 && waiting.length >= MAX_WAITING_NOTICES) return { error: 'busy' };
    rate.sent.push({ at: time, text: value.text });
    const notice = { ...value, id, at: time };
    if (!active || active.id === id) show(notice);
    else if (queued >= 0) waiting[queued] = notice;
    else waiting.push(notice);
    return {};
  }

  return {
    state: () => snapshot,
    subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; },
    configure(value: Host | undefined) {
      host = value;
      for (const id of statusRates.keys()) if (!value?.statuses.has(id)) clearStatus(id);
      for (const id of noticeRates.keys()) if (!value?.allowed.has(id)) noticeRates.delete(id);
      waiting = waiting.filter((notice) => value?.notices.has(notice.id));
      if (snapshot.notice && !value?.notices.has(snapshot.notice.id)) next();
      sync();
    },
    acceptStatus,
    acceptNotice,
    forgetOutput,
    sync,
    dismiss: next,
    move(ids: readonly string[], id: string, offset: -1 | 1) {
      const current = presentationOrder(ids, (orderKept ? storedIds(ORDER_KEY) : undefined) ?? snapshot.order, (item) => item);
      const from = current.indexOf(id);
      const to = from + offset;
      if (from < 0 || to < 0 || to >= current.length) return;
      [current[from], current[to]] = [current[to]!, current[from]!];
      try { localStorage.setItem(ORDER_KEY, JSON.stringify(current)); orderKept = true; } catch { orderKept = false; /* the choice works for this window */ }
      set({ ...snapshot, order: current });
    },
    mute(id: string, on: boolean) {
      const nextMuted = new Set((mutesKept ? storedIds(MUTE_KEY) : undefined) ?? snapshot.muted);
      if (on) nextMuted.add(id);
      else nextMuted.delete(id);
      try { localStorage.setItem(MUTE_KEY, JSON.stringify([...nextMuted])); mutesKept = true; } catch { mutesKept = false; /* the choice works for this window */ }
      set({ ...snapshot, muted: nextMuted });
      if (on) {
        waiting = waiting.filter((notice) => notice.id !== id);
        if (snapshot.notice?.id === id) next();
      }
    },
  };
}

export const pluginPresentation = createPresentation();
