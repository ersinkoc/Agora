import { tellChances, whenToldHere } from '../net/tellOnce';
import * as Dialog from './kit/Dialog';
import { clearedBanner } from './composerClear';
import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import { type AttentionMode, attentionPrefs, isTypingTarget, mayInterrupt, modalKind, notifyDelay, notifyText, remindText, shorten, shownKey, waitedFor, WHO_MAX, whoOf, type NotifyMode, type Presence, type RemindEvery } from '../net/attention';
import { appNotify, desktopNotifyPrefs, notifiable, sendToApp, shellEvents } from '../net/desktopNotify';
import { titleWithCount } from '../net/alert';
import { onScreen } from '../net/onScreen';
import { audible, soundPrefs, type SoundEvent } from '../net/sounds';
import { SAFE } from '../plugins/safe';
import { playSound } from './chime';
import { useReminders, type Reminder } from './useReminders';
import { type AttentionItem, type NoticeItem, askLine } from '../net/fleet';
import { hubNow } from '../net/hubClock';
import { flowEndTitle } from './FlowEndCard';
import { approvalName } from '../net/approvalText';
import { pairTitle } from './pairChoice';
import { AlwaysNote, alwaysNoteId } from './AllowAlways';
import { type ApprovalModel, visible } from '../net/view';
import { needsPanel } from '../net/needsPanel';
import { pinnedOnScreen } from '../net/pinnedOnScreen';
import { kindOf } from './AgentTile';
import { AnswerButtons, ApprovalRequest, ASK_ICON, askKind, askTitle } from './ApprovalRequest';
import { AgentAvatar, Button, Tag } from './kit';
import { ReviewDialog, type ReviewResolve } from './ReviewRequest';
import type { StartChoice } from './StartApproval';
import { ApprovalTrustNotice } from './TrustHint';
import { ShareHolds, useAnswerGuard, useAnswerHolds } from './useAnswerGuard';
import { RequestWaiting } from './RequestWaiting';
import { useRootMark } from '../design/rootMark';

// "Needs you" must never be invisible (docs/ux/main-window.md): the list, the counts and the tab stay where they are; this layer adds, by
// this device's choice, a card over the window and a notification while the window is in the background. It holds only memory: what was
// put off with Later, what is open and when it appeared are not stored anywhere.

// `choice`: a start's grant, chosen in Review (#1070); the card itself never sends one.
type Resolve = (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => Promise<unknown> | unknown;

// #1070: a start or a switch to act without asking is read in Review, opened from this card in its place (one Review, not the agent's card
// and a second Review there). A switch the window cannot read keeps the old way, to its full card.
const reviewsHere = (it: NoticeItem): it is Extract<NoticeItem, { kind: 'approval' }> => it.kind === 'approval' && !!(it.approval.start || it.approval.skip);

// What the person is doing, read when it matters: whether the window is the one in front, and whether keys are going into a field or a
// terminal. Re-read on every focus change, every typed key and, while something waits, twice a second.
function usePresence(waiting: boolean) {
  const lastKey = useRef(-Infinity);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const bump = () => setTick((n) => n + 1);
    const typed = (e: Event) => { if (isTypingTarget(e.target as Element | null)) { lastKey.current = Date.now(); } };
    const keys = ['keydown', 'input', 'compositionupdate'] as const;
    for (const k of keys) window.addEventListener(k, typed, true);
    const bumps = ['focus', 'blur', 'focusin', 'focusout'] as const;
    for (const k of bumps) window.addEventListener(k, bump, true);
    document.addEventListener('visibilitychange', bump);
    return () => {
      for (const k of keys) window.removeEventListener(k, typed, true);
      for (const k of bumps) window.removeEventListener(k, bump, true);
      document.removeEventListener('visibilitychange', bump);
    };
  }, []);
  useEffect(() => {
    if (!waiting) return;
    const h = setInterval(() => setTick((n) => n + 1), 500);
    return () => clearInterval(h);
  }, [waiting]);
  const read = (): Presence => ({ focused: inFront(), typing: isTypingTarget(document.activeElement), lastKeyMs: lastKey.current, nowMs: Date.now() });
  return { read, tick };
}
const inFront = () => document.visibilityState === 'visible' && document.hasFocus();

/** Other requests share this layer's one slot, keeping their own answer steps and guards. */
export interface QueuedDialog {
  key: string;
  // done() defers; done(true) finishes presentation until the source removes this request. Neither is an answer itself.
  render: (more: number, done: (answered?: boolean) => void) => ReactNode;
}
const NO_DIALOGS: readonly QueuedDialog[] = [];

export function AttentionLayer({ items, stale = false, phone = false, quiet = false, before = NO_DIALOGS, after, onResolve, onReview, clock = Date.now, play = playSound }: {
  items: readonly NoticeItem[];
  // t-5810: the clock the reminders read and how a sound is played (tests replace both).
  clock?: () => number;
  play?: typeof playSound;
  stale?: boolean;
  phone?: boolean;
  // The window shell (t-3703, ADR-0024 Amendment A): a request has one home there (Home's card and the Needs you place), so this layer opens
  // no card and shows no banner for it. Requests to join and the address card still open here; the tab title, the app badge and a
  // background notification still count.
  quiet?: boolean;
  // Floating requests to join precede attention; confirming the address follows it. The open card always keeps its place.
  before?: readonly QueuedDialog[];
  after?: QueuedDialog;
  onResolve?: Resolve;
  onReview: (it: NoticeItem) => void;
}) {
  const mode = useSyncExternalStore(attentionPrefs.subscribe, () => attentionPrefs.mode(), () => 'modal' as AttentionMode);
  const notifyMode = useSyncExternalStore(attentionPrefs.subscribe, () => attentionPrefs.notify(), () => 'off' as NotifyMode);
  const remindEvery = useSyncExternalStore(attentionPrefs.subscribe, () => attentionPrefs.remind(), () => 0 as RemindEvery);
  const [later, setLater] = useState<ReadonlyMap<string, 'later' | 'answered'>>(new Map());
  const [openKey, setOpenKey] = useState<string | undefined>();
  // The start or switch whose Review this layer opened, by request id: drawn from the list as it is now, so a request that leaves the list
  // takes the dialog with it. While it is open no card opens over it.
  const [reviewId, setReviewId] = useState<string | undefined>();
  const reviewing = reviewId === undefined ? undefined : items.find((i): i is Extract<NoticeItem, { kind: 'approval' }> => reviewsHere(i) && i.approval.id === reviewId);
  const holds = useAnswerHolds([]);
  // Gone from the list: forgotten, so the same request asked again later does not open Review by itself.
  useEffect(() => { if (reviewId !== undefined && !reviewing) setReviewId(undefined); }, [reviewId, reviewing]);
  const external = useMemo(() => after ? [...before, after] : before, [before, after]);
  const externalKeys = useMemo(() => new Set(external.map((d) => d.key)), [external]);
  // t-11727 (docs/ux/agent-chat.md F14): a request pinned in a chat on screen is already in front of the person, where it is answered, so
  // no card opens over the page for it (one already open keeps its place); it opens as before once that chat is closed, hidden or
  // scrolled away. It still counts in the title, the badge, the reminders' sound and Home.
  const pinnedVersion = useSyncExternalStore(pinnedOnScreen.subscribe, pinnedOnScreen.version, () => 0);
  const candidates = useMemo(() => items.filter((i) => modalKind(i) && !later.has(i.key) && !externalKeys.has(i.key)
    && (i.key === openKey || !pinnedOnScreen.has(i.key))),
  // eslint-disable-next-line react-hooks/exhaustive-deps -- pinnedVersion moves whenever pinnedOnScreen changes
  [items, later, externalKeys, openKey, pinnedVersion]);
  const modalOn = mode === 'modal' && !phone && !quiet;
  const other = external.find((d) => d.key === openKey && !later.has(d.key));
  const open = modalOn && !other && !reviewing ? candidates.find((i) => i.key === openKey) : undefined;
  const active = !!other || !!open || !!reviewing;
  const activeKey = useRef<string | undefined>(undefined);
  activeKey.current = reviewing?.key ?? other?.key ?? open?.key;
  const advance = useRef(false);
  const { read, tick } = usePresence(modalOn && !active && candidates.length > 0);

  // t-5810: a request that stays unanswered is told about again, on the rules of net/attention.ts (remindStep): the Needs you sound, a
  // notification while the window is in the background, and the card again (put off with Later or not, once it may interrupt).
  const remindLive = useRef({ items, mode, notifyMode, play });
  // t-15686: a flow's end is told once for each stage, never again as a request that waits.
  const asks = useMemo(() => items.filter((i): i is AttentionItem => i.kind !== 'flow'), [items]);
  remindLive.current = { items: asks, mode, notifyMode, play };
  // t-13718: the notification on screen (one tag, so the last one shown). Once nothing waits, as when the request was answered on the
  // phone or in another window, it is taken away: one left there would call the person to nothing. Not while the link is lost: what
  // the window knows then is not the hub's word that nothing waits.
  const shown = useRef<Notification | undefined>(undefined);
  useEffect(() => {
    if (items.length > 0 || stale || !shown.current) return;
    try { shown.current.close(); } catch { /* already gone */ }
    shown.current = undefined;
  }, [items.length, stale]);
  const reminders = useReminders(asks, remindEvery, (r: Reminder) => {
    const l = remindLive.current;
    const dueItems = r.due.map((k) => l.items.find((i) => i.key === k)).filter((i): i is NoticeItem => !!i);
    const agentOf = (i: NoticeItem) => (i.kind === 'approval' ? i.approval.agentId : i.kind === 'agent' ? i.agent.id : undefined);
    const ev: SoundEvent = { kind: 'needs-you', agent: dueItems.length === 1 && dueItems[0] ? agentOf(dueItems[0]) : undefined };
    // t-13718: in front this window does as before; in the background it tells only when it is this computer's one to (net/tellOnce.ts).
    const tell = () => {
      const where = { visible: document.visibilityState === 'visible', focused: document.hasFocus(), viewing: onScreen.get().focused };
      if (audible(ev, soundPrefs.get(), soundPrefs.muted(), where, SAFE)) l.play('needs-you', soundPrefs.get().volume);
      if (!inFront()) {
        if (appNotify.supported()) {
          // The app words its own notification ("… needs you"): it is told which agents still wait.
          if (notifiable(ev, desktopNotifyPrefs.get(), where, SAFE)) {
            const evs = l.items.map(agentOf).filter((a): a is string => !!a).map((agent): SoundEvent => ({ kind: 'needs-you', agent }));
            const named = shellEvents(evs, (id) => { const it = l.items.find((i) => agentOf(i) === id); return it ? whoOf(it).name : undefined; });
            if (named.length > 0) sendToApp(named);
          }
        } else if (l.mode !== 'off' && l.notifyMode !== 'off' && canNotify()) {
          shown.current = showReminder(remindText(l.items, r.book, l.notifyMode, r.now), () => { window.focus(); reveal(); }) ?? shown.current;
        }
      }
    };
    if (inFront()) tell(); else whenToldHere(tell);
    // The card comes back for what was put off with Later; an answered one stays answered until it leaves the list.
    setLater((m) => (r.due.some((k) => m.get(k) === 'later') ? new Map([...m].filter(([k, state]) => state === 'answered' || !r.due.includes(k))) : m));
  }, clock);

  // The tab title and the app badge carry the count whatever the choice: they are the quietest way and they are never taken away. The
  // title also says how long the oldest has waited (t-5810), looked at again each minute; the badge takes a number only, so it stays the count.
  const baseTitle = useRef(document.title);
  const [minute, setMinute] = useState(0);
  useEffect(() => {
    if (items.length === 0) return;
    const h = setInterval(() => setMinute((n) => n + 1), 60_000);
    return () => clearInterval(h);
  }, [items.length]);
  useEffect(() => () => { document.title = baseTitle.current; }, []);
  useEffect(() => {
    const waited = waitedFor(reminders.waiting(), clock());
    document.title = waited && (waited.hours > 0 || waited.minutes > 0)
      ? t('attention-title-waiting', { count: items.length, time: t('remind-time-short', waited), title: baseTitle.current })
      : titleWithCount(baseTitle.current, items.length);
    try { const nav = navigator as Navigator & { setAppBadge?: (n?: number) => Promise<void>; clearAppBadge?: () => Promise<void> }; void (items.length > 0 ? nav.setAppBadge?.(items.length) : nav.clearAppBadge?.())?.catch(() => {}); } catch { /* no badge here */ }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [items, minute]);

  // Later can be revealed again; an answered request stays suppressed until it leaves the source list. Neither removes source data.
  useEffect(() => {
    const here = new Set([...items.map((i) => i.key), ...externalKeys]);
    setLater((l) => (l.size === 0 || [...l.keys()].every((k) => here.has(k)) ? l : new Map([...l].filter(([k]) => here.has(k)))));
  }, [items, externalKeys]);

  // New attention interrupts only in front without typing. Once open, a card stays until answered, reviewed or put off; new requests
  // wait behind it, so what is under the pointer never changes by itself.
  useEffect(() => {
    if (active) return;
    const join = before.find((d) => !later.has(d.key));
    const first = modalOn ? candidates[0] : undefined;
    const address = after && !later.has(after.key) ? after : undefined;
    // Attention waiting for the keyboard never lets an address card jump ahead of it.
    const presence = read();
    // Following an explicit answer/Later continues this queue even if the departing dialog restores focus to a field. Every new
    // attention card still earns its own dwell; a background window never gets a new attention card.
    const continuing = advance.current && presence.focused;
    advance.current = false;
    const next = join?.key ?? (first ? (continuing || mayInterrupt(presence) ? first.key : undefined) : address?.key);
    if (next !== openKey) setOpenKey(next);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, before, after, later, modalOn, candidates, openKey, tick]);

  // A notification or banner never replaces a card already under the pointer.
  const latest = useRef({ items, modalOn, onReview, active, before, after, externalKeys, later });
  latest.current = { items, modalOn, onReview, active, before, after, externalKeys, later };
  const reveal = () => {
    const c = latest.current;
    if (c.active) return;
    const unanswered = (key: string) => c.later.get(key) !== 'answered';
    const all = c.items.filter((i) => modalKind(i) && !c.externalKeys.has(i.key) && unanswered(i.key) && !pinnedOnScreen.has(i.key));
    const next = c.before.find((d) => unanswered(d.key))?.key ?? (c.modalOn ? all[0]?.key : undefined) ?? (c.after && unanswered(c.after.key) ? c.after.key : undefined);
    if (next) { setLater((l) => new Map([...l].filter(([, state]) => state === 'answered'))); setOpenKey(next); return; }
    const first = c.items.find((i) => unanswered(i.key));
    if (first) c.onReview(first);
  };

  // A notification while the window is in the background, once per burst, only when the person turned it on here.
  // A request counts as told about only once a notification went out for it (or it was answered and left the list): one that arrived while the
  // window was in front, and is still unanswered when the window goes to the background, is told about then.
  const notified = useRef<Set<string>>(new Set());
  const chances = useSyncExternalStore(tellChances.subscribe, tellChances.get, tellChances.get);
  const lastSent = useRef<number | undefined>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const live = useRef({ items, notifyMode });
  live.current = { items, notifyMode };
  useEffect(() => {
    const here = new Set(items.map((i) => i.key));
    notified.current = new Set([...notified.current].filter((k) => here.has(k)));
    if (mode === 'off' || notifyMode === 'off' || !canNotify()) {
      if (timer.current !== undefined) { clearTimeout(timer.current); timer.current = undefined; }
      return;
    }
    const fresh = items.filter((i) => !notified.current.has(i.key));
    if (fresh.length === 0 || timer.current !== undefined) return;
    const send = () => {
      timer.current = undefined;
      const now = live.current;
      if (now.items.length === 0 || now.notifyMode === 'off' || inFront() || !canNotify()) return;
      // t-13718: told once on this computer: not while another window of this person is in front, and by one window in the background.
      // A request counts as told here only once this window told it; one it was not to tell, it looks at again at the next chance.
      whenToldHere(() => {
        const then = live.current;
        if (then.items.length === 0 || then.notifyMode === 'off' || inFront() || !canNotify()) return;
        // Two changes of the list while the locks answered: the first one's notification said it already.
        if (then.items.every((i) => notified.current.has(i.key))) return;
        lastSent.current = Date.now();
        notified.current = new Set(then.items.map((i) => i.key));
        shown.current = show(then.items, then.notifyMode, () => { window.focus(); reveal(); }) ?? shown.current;
      });
    };
    // `send` goes out only while the window is in the background; when it is in front, the next change of focus looks again.
    const wait = notifyDelay(lastSent.current, Date.now());
    if (wait === 0) send(); else timer.current = setTimeout(send, wait);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [items, mode, notifyMode, tick, chances]);
  useEffect(() => () => { if (timer.current !== undefined) clearTimeout(timer.current); }, []);

  const putOff = (key: string, answered = false) => { if (!answered) reminders.snooze(key); if (activeKey.current === key) advance.current = true; setLater((l) => new Map(l).set(key, answered ? 'answered' : l.get(key) ?? 'later')); setOpenKey((current) => current === key ? undefined : current); };

  // The banner: not modal, in a corner, never over what is typed into. Banner mode shows it whenever something needs the person; modal
  // mode shows it for what the card is holding back (waiting for focus, or put off).
  // Hidden while the Needs you lists on screen show every item it counts (the side panel on that subject, a panel of the layout, or the
  // Office's list of what it draws): it would be a third copy. An item no list shows (another project's, a machine asking to join) keeps it.
  useSyncExternalStore(needsPanel.subscribe, needsPanel.version, () => 0);
  const queuedItems = items.filter((i) => modalKind(i) && !externalKeys.has(i.key) && !pinnedOnScreen.has(i.key));
  const counted = mode === 'banner' ? items.filter((i) => !pinnedOnScreen.has(i.key)) : queuedItems;
  const listShown = counted.length > 0 && counted.every((i) => needsPanel.covers(i.key));
  const waitingKeys = new Set([...external.filter((d) => !later.has(d.key)).map((d) => d.key), ...(modalOn ? candidates.map((i) => i.key) : [])]);
  if (reviewing) waitingKeys.delete(reviewing.key);
  if (openKey) waitingKeys.delete(openKey);
  const more = waitingKeys.size;
  const resolved: Resolve | undefined = onResolve ? async (a, ...args) => {
    const result = await onResolve(a, ...args);
    if (result !== false) {
      const item = items.find((i) => i.kind === 'approval' && i.approval.id === a.id);
      if (item) putOff(item.key, true);
      setReviewId((current) => current === a.id ? undefined : current);
    }
    return result;
  } : undefined;
  const showBanner = !phone && !quiet && mode !== 'off' && !active && !listShown && counted.length > 0;
  useRootMark('attention-banner', showBanner);
  return (
    <>
      {quiet && !phone && mode !== 'off' && <ShellNotice items={items} stale={stale} />}
      {showBanner && (
        <div ref={clearedBanner} role="status" aria-live="polite" className="attention-banner fixed bottom-[max(1rem,var(--composer-clear,0px))] end-4 z-30 flex max-w-[min(26rem,calc(100vw-2rem))] items-center gap-3 rounded-l border border-line bg-surface-1 px-3 py-2 shadow-card">
          <span className="min-w-0 flex-1 text-sm font-medium text-needs-you">{t('attention-banner', { count: counted.length })}</span>
          <button type="button" className="button" onClick={reveal}>{t('attention-review')}</button>
        </div>
      )}
      {other ? <div key={other.key}>{other.render(more, (answered) => putOff(other.key, answered))}</div> : reviewing ? <ShareHolds holds={holds}>
        <ReviewDialog approval={reviewing.approval} agent={reviewing.agent} moreWaiting={more} stale={stale} onResolve={resolved ? (ok, choice) => resolved(reviewing.approval, ok, choice) as ReturnType<ReviewResolve> : undefined} onClose={() => { putOff(reviewing.key); setReviewId((current) => current === reviewing.approval.id ? undefined : current); }} />
      </ShareHolds> : open ? <AttentionCard key={open.key} item={open} more={more} stale={stale} onResolve={resolved} onLater={() => putOff(open.key)}
        onReview={(it) => { putOff(open.key); if (reviewsHere(it)) setReviewId(it.approval.id); else onReview(it); }} /> : null}
    </>
  );
}

// The shell suppresses floating cards. Its counts may be out of focus, so announce new work
// through a mounted region. Insert a child even when one request replaces another at the same count.
function ShellNotice({ items, stale }: { items: readonly NoticeItem[]; stale: boolean }) {
  const prior = useRef<readonly NoticeItem[]>([]);
  const [notice, setNotice] = useState<NoticeItem>();
  useEffect(() => {
    if (stale) { setNotice(undefined); return; }
    const seen = new Set(prior.current.map((item) => item.key));
    const incoming = items.find((item) => item.kind !== 'pair' && !seen.has(item.key));
    prior.current = items;
    if (incoming) setNotice(incoming);
    else if (items.length < seen.size) setNotice(undefined);
  }, [items, stale]);
  return <div className="sr-only" aria-live="polite" aria-atomic="true" data-attention-notice="">
    {notice?.kind === 'approval' && <span key={notice.key}>{askTitle(notice.approval, shorten(whoOf(notice).name || approvalName(notice.approval), WHO_MAX))}</span>}
    {notice?.kind === 'flow' && <span key={notice.key}>{flowEndTitle(notice.end, hubNow())}</span>}
    {notice?.kind === 'agent' && <AgentNotice key={notice.key} name={notice.agent.name} />}
  </div>;
}

// The agent's state can arrive just before the request it refers to. Give the specific title
// a chance to replace this fallback. Only speech waits, never the card or its controls.
function AgentNotice({ name }: { name: string }) {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setReady(true), 500);
    return () => window.clearTimeout(timer);
  }, []);
  return ready ? <span>{t('notify-body-named', { name: shorten(name, WHO_MAX) })}</span> : null;
}

// Not inside a desktop app with notifications of its own (net/desktopNotify.ts): the page has no permission for the browser's there.
const canNotify = () => !appNotify.supported() && typeof Notification !== 'undefined' && Notification.permission === 'granted';

// Generic by default; the names only when asked for. Never the request: see `notifyText`.
// A reminder (t-5810): fixed words and the waiting time only, under the same tag, so it replaces the last notification.
function showReminder(text: ReturnType<typeof remindText>, onClick: () => void): Notification | undefined {
  try {
    const n = new Notification(t(text.title.id), { body: t(text.body.id, { ...text.body.params, time: t('remind-time', text.waited) }), tag: text.tag });
    n.onclick = () => { try { n.close(); } catch { /* already gone */ } onClick(); };
    return n;
  } catch { return undefined; /* not allowed here */ }
}

function show(items: readonly NoticeItem[], how: NotifyMode, onClick: () => void): Notification | undefined {
  const text = notifyText(items, how);
  try {
    const n = new Notification(t(text.title.id), { body: t(text.body.id, text.body.params), tag: text.tag });
    n.onclick = () => { try { n.close(); } catch { /* already gone */ } onClick(); };
    return n;
  } catch { return undefined; /* not allowed here */ }
}

function AttentionCard({ item, more, stale, onResolve, onReview, onLater }: {
  item: NoticeItem;
  more: number;
  stale: boolean;
  onResolve?: Resolve;
  onReview: (it: NoticeItem) => void;
  onLater: () => void;
}) {
  const kind = modalKind(item);
  const x = item.kind === 'approval' ? item.approval : undefined;
  // T44 through the shared guard (`useAnswerGuard`, as every other surface; #1052): what is displayed has a dwell of its own, and every change
  // of it (another request, the same one with other words, another agent or machine) starts it again, and so do the person coming back to
  // the window (focus, or the tab shown again: at once, so a press in the same batch sends nothing) and the link coming back. A click that
  // was aimed at something else must not land on Allow. The holds are the window's (#1048): a request answered, or on its way, from any
  // surface is not answerable here, one answered here is held there; while an answer goes the buttons are off, "Answer sent" (with Review)
  // only once it went, and a failed answer is answerable again after a fresh dwell.
  const key = shownKey(item);
  const guard = useAnswerGuard(x ? [x.id] : [], (status) => JSON.stringify([key, x ? status(x.id) : '']), stale);
  // The single rule for Allow and Deny: a plain request, whole on screen, past its dwell, not held by the window, the link up.
  const canAnswer = kind === 'answer' && !!x && !!onResolve && guard.canAnswer(x.id);
  const sentHere = !!x && guard.status(x.id) === 'sent';
  const answer = (ok: boolean, always = false) => {
    if (kind !== 'answer' || !x || !onResolve) return;
    guard.answer(x.id, () => (always ? onResolve(x, ok, undefined, true) : onResolve(x, ok)));
  };
  const content = useRef<HTMLDivElement>(null);
  // Said to a screen reader when the card opens (the card is an alert dialog; this is the short version of why).
  const [announce, setAnnounce] = useState('');
  // A request to join is a machine's (or a browser's), not an agent's: said as its title says it.
  const pairCard = item.kind === 'pair' ? item.card : undefined;
  useEffect(() => { setAnnounce(pairCard ? pairTitle(pairCard) : t('notify-body', { count: 1 })); }, [pairCard]);
  const w = whoOf(item);
  const name = shorten(w.name || (x ? approvalName(x) : ''), WHO_MAX);
  const machine = shorten(w.machine, WHO_MAX);
  const agent = item.kind === 'pair' || item.kind === 'flow' ? undefined : item.agent;
  const why = 'attention-why';
  // The title is the ask itself, in the window's words ("codex · teal wants to run a command"), with the agent's avatar and the machine
  // as a tag; the request's own words are under it, whole (`attention-what`).
  const title = item.kind === 'pair' ? pairTitle(item.card) : x ? askTitle(x, name) : name;
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onLater(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content ref={content} role="alertdialog" tabIndex={-1} aria-describedby="attention-what" onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.focus(); }}
          className="attention-card fixed left-1/2 top-1/2 z-50 flex max-h-[calc(100vh-2rem)] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col rounded-m shadow-pop outline-none">
          <ApprovalRequest density="full" icon={item.kind === 'pair' ? 'machine' : x ? ASK_ICON[askKind(x)] : 'bell'}
            titleWrap={(head) => <Dialog.Title asChild>{head}</Dialog.Title>}
            avatar={agent || x ? <AgentAvatar agentId={agent?.id} accent={agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} /> : undefined}
            title={<span className="attention-who break-words">{title}</span>}
            where={machine ? <Tag>{machine}</Tag> : undefined}
            actions={<>
              <Button onClick={onLater}>{t('attention-later')}</Button>
              {/* ADR-0106: a viewer's window (no `onResolve`) shows the request with no answers: the hub would refuse them. */}
              {kind === 'answer' && x && onResolve && <AnswerButtons approval={x} off={{ 'aria-disabled': !canAnswer, 'aria-describedby': stale ? why : undefined }} alwaysNote={alwaysNoteId(x, 'attention')}
                onDeny={() => answer(false)} onAllow={() => answer(true)}
                // ADR-0101: offered as well as a single answer (a request that offers only "always" is read in its full card, `decidableInline`).
                onAlways={x.always && !x.always.only ? () => answer(true, true) : undefined} />}
              {(kind === 'review' || (kind === 'answer' && sentHere)) && <Button variant="primary" onClick={() => onReview(item)}>{t('attention-review')}</Button>}
            </>}>
            <p aria-live="assertive" className="attention-announce sr-only">{announce}</p>
            <div id="attention-what" className="min-h-0 overflow-auto">
              {kind === 'answer' && x && <p className="attention-ask m-0 whitespace-pre-wrap break-words font-mono text-sm text-ink">{visible(askLine(x.action, x.detail))}</p>}
              {kind === 'answer' && x?.always && <AlwaysNote approval={x} surface="attention" className="mt-2" />}
              {/* The title already says who wants to start another agent; this says where it is read. */}
              {kind === 'review' && x && x.start && <p className="m-0 text-sm text-ink">{t('attention-start-read')}</p>}
              {kind === 'review' && x && (x.skip || x.skipUnknown) && <p className="m-0 text-sm text-ink">{t('attention-skip', { name })}</p>}
              {kind === 'review' && x && !x.start && !x.skip && !x.skipUnknown && <>
                <p className="m-0 mb-2 text-sm text-ink">{t('attention-ask-review')}</p>
                <pre className="attention-ask m-0 whitespace-pre-wrap break-words font-mono text-sm text-ink">{visible(askLine(x.action, x.detail))}</pre>
              </>}
              {item.kind === 'pair' && <p className="m-0 text-sm text-ink">{t('attention-pair')}</p>}
            </div>
            <RequestWaiting count={more} />
            {kind === 'answer' && sentHere && <p role="status" className="attention-sent m-0 text-sm text-muted">{t('attention-sent')}</p>}
            {stale && kind === 'answer' && onResolve && <p id={why} className="m-0 text-sm text-muted">{t('fleet-stale-no-answer')}</p>}
            {kind === 'answer' && !onResolve && <p className="m-0 text-sm text-muted" data-watching>{t('approval-watching')}</p>}
            {kind === 'answer' && x && onResolve && <ApprovalTrustNotice approvalId={x.id} />}
          </ApprovalRequest>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
