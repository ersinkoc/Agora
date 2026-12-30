// The "Needs you" attention layer's rules (docs/ux/main-window.md, "Needs you, loudly"), pure: no DOM except where a function takes the
// element or the clock as an argument. The window may open a modal for something that needs the person, and a system notification when
// the window is in the background, but only by these rules: never over what the person is typing, never with text the agent wrote in a
// notification, and never an answer that a stray click or key can give.
import { decidableInline } from './fleet';
import type { NoticeItem } from './fleet';
import { hasHidden } from './hidden';
import { gapOver } from './sounds';
import { visible } from './view';

// How the window gets the person's attention. `modal`: a card over the window for a request that can be answered or reviewed; `banner`:
// a small non-modal strip; `off`: neither (the Needs you list and the counts stay everywhere, always). Kept per device.
export type AttentionMode = 'modal' | 'banner' | 'off';
export const ATTENTION_MODES: readonly AttentionMode[] = ['modal', 'banner', 'off'];
// What a system notification says when the window is in the background. `generic`: no name at all; `named`: the agent and machine names.
// A notification never carries what is asked (a request's text, a command, a path), whatever the choice.
export type NotifyMode = 'off' | 'generic' | 'named';
export const NOTIFY_MODES: readonly NotifyMode[] = ['off', 'generic', 'named'];

export const parseMode = (raw: unknown): AttentionMode => (raw === 'banner' || raw === 'off' ? raw : 'modal');
export const parseNotify = (raw: unknown): NotifyMode => (raw === 'generic' || raw === 'named' ? raw : 'off');

// Both choices belong to this browser only, like the idle lock and the theme: storage that is blocked or full means they hold for this visit.
const MODE_KEY = 'agora.attention.mode';
const NOTIFY_KEY = 'agora.attention.notify';
const REMIND_KEY = 'agora.attention.remind';
type Kv = Pick<Storage, 'getItem' | 'setItem'>;
const local = (): Kv | undefined => { try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; } };
const read = (key: string, kv: Kv | undefined): string | undefined => { try { return kv?.getItem(key) ?? undefined; } catch { return undefined; } };
const write = (key: string, value: string, kv: Kv | undefined) => { try { kv?.setItem(key, value); } catch { /* holds for this visit */ } };

let mode: AttentionMode | undefined;
let notify: NotifyMode | undefined;
let remind: RemindEvery | undefined;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
export const attentionPrefs = {
  mode: (kv: Kv | undefined = local()): AttentionMode => (mode ??= parseMode(read(MODE_KEY, kv))),
  notify: (kv: Kv | undefined = local()): NotifyMode => (notify ??= parseNotify(read(NOTIFY_KEY, kv))),
  setMode(m: AttentionMode, kv: Kv | undefined = local()) { mode = m; write(MODE_KEY, m, kv); emit(); },
  setNotify(n: NotifyMode, kv: Kv | undefined = local()) { notify = n; write(NOTIFY_KEY, n, kv); emit(); },
  // t-5810: minutes before a waiting request is reminded about again (0: never).
  remind: (kv: Kv | undefined = local()): RemindEvery => (remind ??= parseRemind(read(REMIND_KEY, kv) ?? null)),
  setRemind(m: RemindEvery, kv: Kv | undefined = local()) { remind = m; write(REMIND_KEY, String(m), kv); emit(); },
  subscribe(l: () => void) { listeners.add(l); return () => { listeners.delete(l); }; },
  // For tests: forget what this visit held.
  reset() { mode = undefined; notify = undefined; remind = undefined; emit(); },
  /** t-13718: another window of this browser changed one of these: read it again, as the sounds do (#1232). Each window decides alone
   *  whether to tell, so one that kept an old choice in memory could leave the person untold. */
  changedElsewhere(key: string | null) {
    if (key !== null && key !== MODE_KEY && key !== NOTIFY_KEY && key !== REMIND_KEY) return;
    if (key === null || key === MODE_KEY) mode = undefined;
    if (key === null || key === NOTIFY_KEY) notify = undefined;
    if (key === null || key === REMIND_KEY) remind = undefined;
    emit();
  },
};
// The browser tells every other window when one writes storage; `null` is a cleared storage.
if (typeof window !== 'undefined') window.addEventListener('storage', (e) => attentionPrefs.changedElsewhere(e.key));

// What the modal can do for an item. `answer`: a plain yes or no that is shown whole (the fleet console's `decidableInline`): Allow and
// Deny. `review`: anything else that is a request (a start, settings, a long, multi-line or structured text, a hidden character, a machine
// asking to join): the modal says what and offers Review, which goes to the full card. An agent that waits in its terminal with no
// request open has no modal (nothing to answer or review here): the banner and the list carry it.
export type ModalKind = 'answer' | 'review';
export function modalKind(it: NoticeItem): ModalKind | undefined {
  if (it.kind === 'pair') return 'review';
  if (it.kind === 'approval') return decidableInline(it.approval) ? 'answer' : 'review';
  return undefined;
}

// A modal's buttons stay dead for this long after it appeared or after what it shows changed (the dock's rule, docs/ux/phone.md): a click
// meant for what was there before must not land on what replaced it.
export const ATTENTION_DWELL_MS = 600;
// After the last key typed into a field or a terminal, the person still counts as typing for this long.
export const TYPING_QUIET_MS = 1500;
// One notification per burst: a second one waits at least this long after the first.
export const NOTIFY_WINDOW_MS = 15_000;

// Who asks, as the card's "who" line shows it: the agent's (or the asking machine's) name and the machine's name, as written.
export function whoOf(it: NoticeItem): { name: string; machine: string } {
  if (it.kind === 'pair') return { name: it.card.name, machine: '' };
  if (it.kind === 'approval') return { name: it.agent?.name || it.approval.agentName, machine: it.agent?.machine || it.approval.machineName || '' };
  if (it.kind === 'flow') return { name: it.end.name, machine: '' };
  return { name: it.agent.name, machine: it.agent.machine };
}
// A cut for a name placed in the card's "who" line, so a very long one never pushes the buttons out of view.
export const WHO_MAX = 60;
export const shorten = (s: string, max: number): string => {
  // Each character is made visible on its own and a cut falls between characters, so a hidden one's `\u{…}` is drawn whole or not at all.
  const parts = Array.from(s.replace(/\s+/g, ' ').trim(), visible);
  const kept: string[] = [];
  let used = 0;
  for (const part of parts) {
    used += Array.from(part).length;
    if (used > max) return `${kept.join('')}…`;
    kept.push(part);
  }
  return kept.join('');
};

// A key for everything the card displays: the request and every word shown of it, and who asks (the agent, the machine, the kind of
// request to join). A change of any of it restarts the dwell.
export function shownKey(it: NoticeItem): string {
  const who = whoOf(it);
  const parts = [it.key, who.name, who.machine];
  if (it.kind === 'approval') parts.push(it.approval.action, it.approval.detail, it.approval.start ? 's' : '');
  // ADR-0101: the offer changes the card's words and buttons (the note, the agent's label, a third button).
  if (it.kind === 'approval' && it.approval.always) parts.push('always', it.approval.always.label, it.approval.always.optionId, it.approval.always.only ? 'only' : '');
  if (it.kind === 'pair') parts.push(it.card.kind, it.card.number);
  // The dialog draws the agent's avatar (its colour and its kind's letter): a change of it is a change of what is shown.
  if (it.kind !== 'pair' && it.kind !== 'flow' && it.agent) parts.push(it.agent.accent, it.agent.kind ?? '');
  return parts.join('\u0001');
}

// Whether an element takes typed text: a field, a select, anything editable, a terminal (xterm keeps a hidden textarea).
export function isTypingTarget(el: Element | null | undefined): boolean {
  // An event's target may be the document or the window, which are not elements.
  if (!el || typeof el.getAttribute !== 'function') return false;
  if (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName)) return true;
  if ((el as HTMLElement).isContentEditable) return true;
  const role = el.getAttribute('role');
  return role === 'textbox' || role === 'searchbox' || role === 'combobox' || !!el.closest('.xterm');
}

export interface Presence { focused: boolean; typing: boolean; lastKeyMs: number; nowMs: number }
// A modal may open only when the window is focused and the person is not typing: not in a field or a terminal, and not within
// TYPING_QUIET_MS of a key in one. Otherwise it waits (the banner and the list show it) and nothing takes a keystroke.
export const mayInterrupt = (p: Presence): boolean => p.focused && !p.typing && gapOver(p.lastKeyMs, p.nowMs, TYPING_QUIET_MS);

// When a notification may go out: 0 now, else after this many milliseconds (one trailing notification at the end of the window).
export const notifyDelay = (lastMs: number | undefined, nowMs: number): number => (lastMs === undefined || gapOver(lastMs, nowMs, NOTIFY_WINDOW_MS) ? 0 : lastMs + NOTIFY_WINDOW_MS - nowMs);

// What a notification says: message ids and parameters only, never anything the agent wrote. `named` adds the agent's and machine's display
// names, and only when each is a plain name (letters, digits, spaces, . _ - @ and the middle dot of "claude · amber", at most NAME_MAX
// characters); anything else, and any burst of more than one, gets the generic text. It never adds a request's action, detail, folder,
// prompt, command or path.
export interface NotifyText { title: { id: string }; body: { id: string; params: Record<string, string | number> }; tag: string }
export const NAME_MAX = 24;
export function plainName(s: string | undefined): string | undefined {
  const v = (s ?? '').replace(/\s+/g, ' ').trim();
  const length = Array.from(v).length;
  return length > 0 && length <= NAME_MAX && !hasHidden(v) && /^[\p{L}\p{N} ._@·-]+$/u.test(v) ? v : undefined;
}
export function notifyText(items: readonly NoticeItem[], how: NotifyMode): NotifyText {
  const tag = 'agora-needs-you'; // one at a time: a newer one replaces the older
  const generic: NotifyText = { title: { id: 'notify-title' }, body: { id: 'notify-body', params: { count: items.length } }, tag };
  const first = items[0];
  // t-15686: a flow is no agent, so a list that holds one is worded without that word; the flow's name stays in the window.
  if (items.some((x) => x.kind === 'flow')) {
    const id = items.length > 1 ? 'attention-banner' : first?.kind === 'flow' && first.end.unassigned !== undefined ? 'notify-body-flow-give' : first?.kind === 'flow' && first.end.over ? 'notify-body-flow-over' : 'notify-body-flow-soon';
    return { ...generic, body: { id, params: { count: items.length } } };
  }
  if (how !== 'named' || items.length !== 1 || !first || first.kind === 'pair') return generic;
  const who = whoOf(first);
  const name = plainName(who.name);
  if (!name) return generic;
  const machine = plainName(who.machine);
  return { title: { id: 'notify-title' }, body: { id: machine ? 'notify-body-named-on' : 'notify-body-named', params: { name, machine: machine ?? '' } }, tag };
}

// t-5810: reminding again about requests that stay unanswered. Each waiting request keeps its own schedule from when it started (the
// machine's `sinceMs`, else when this window first saw it): reminder k (1..REMIND_MAX) is due at start + every·(2^k − 1), so with every =
// 10 min at 10, 30, 70 and 150 minutes, then nothing more. One reminder covers every request that is due then or within REMIND_BATCH_MS,
// never one per request, and two reminders are at least REMIND_BATCH_MS apart. Kept in memory for the visit only.
export const REMIND_CHOICES = [0, 5, 10, 15, 30] as const;
export type RemindEvery = (typeof REMIND_CHOICES)[number];
export const REMIND_DEFAULT: RemindEvery = 10;
export const REMIND_MAX = 4;
export const REMIND_BATCH_MS = 60_000;
export const parseRemind = (raw: unknown): RemindEvery => {
  const n = Number(raw);
  return raw !== null && raw !== '' && (REMIND_CHOICES as readonly number[]).includes(n) ? (n as RemindEvery) : REMIND_DEFAULT;
};

export interface Waiting { readonly start: number; readonly done: number }
export type RemindBook = ReadonlyMap<string, Waiting>;
const MINUTE = 60_000;

// t-13718: the computer's clock set back. The reminders' times are the computer's, so the waiting requests' starts move back with it, by
// as much as the clock moved back beyond the time that passed (a steady clock, which no setting moves, tells how much passed): each
// keeps its real waiting time and its next reminder, and a request that comes later is new. A clock set forward cannot be told from a
// sleep (the steady clock stops during a Mac's sleep), so it counts as time that passed: one reminder for the slots it skipped.
export interface ClockMark { readonly wall: number; readonly steady: number }
/** Below this, the two clocks are taken to agree (timer and rounding drift). */
export const CLOCK_SLACK_MS = 2_000;
/** How far the computer's clock went back since `mark`, beyond the time that passed; 0 when it did not. */
export function setBack(mark: ClockMark | undefined, now: ClockMark): number {
  if (!mark) return 0;
  const back = now.steady - mark.steady - (now.wall - mark.wall);
  return back > CLOCK_SLACK_MS ? back : 0;
}
/** The book with every start moved back by `ms`. */
export function shiftBook(book: RemindBook, ms: number): RemindBook {
  return ms === 0 ? book : new Map([...book].map(([k, w]) => [k, { ...w, start: w.start - ms }]));
}

/** When `w`'s next reminder is due, or Infinity once it had them all (or reminders are off). */
export function remindDue(w: Waiting, everyMin: number): number {
  return everyMin <= 0 || w.done >= REMIND_MAX ? Infinity : w.start + everyMin * MINUTE * (2 ** (w.done + 1) - 1);
}
// How many of `w`'s reminder slots have come by `at`.
const slotsBy = (w: Waiting, everyMin: number, at: number): number => {
  let k = w.done;
  while (k < REMIND_MAX && remindDue({ start: w.start, done: k }, everyMin) <= at) k += 1;
  return k;
};

/** The book for the requests waiting now: a new one starts at its `sinceMs` (never later than now), else now; one that left is dropped
 *  at once, so an answered request never reminds again. A request's start never moves while it waits. t-13718: a request this window
 *  sees for the first time when it has waited already (the window was opened or reloaded, or came back after the link was lost) has the
 *  reminders whose time has passed counted as given: the window's first notification about it tells the person, and a reminder in the
 *  same moment made two at once. Its next reminder comes at its own time. */
export function trackWaiting(book: RemindBook, items: readonly NoticeItem[], now: number, everyMin = 0): RemindBook {
  const next = new Map<string, Waiting>();
  for (const it of items) {
    const had = book.get(it.key);
    const since = 'sinceMs' in it && typeof it.sinceMs === 'number' && it.sinceMs > 0 ? Math.min(it.sinceMs, now) : now;
    next.set(it.key, had ?? { start: since, done: slotsBy({ start: since, done: 0 }, everyMin, now) });
  }
  return next.size === book.size && [...next].every(([k, w]) => book.get(k) === w) ? book : next;
}

/** Later on a request: the slots that have come by now count as used, so it waits for its next one. */
export function snoozeWaiting(book: RemindBook, key: string, everyMin: number, now: number): RemindBook {
  const w = book.get(key);
  if (!w) return book;
  const done = slotsBy(w, everyMin, now);
  return done === w.done ? book : new Map([...book, [key, { ...w, done }]]);
}

export interface RemindStep {
  /** Whether a reminder goes out now. */
  readonly fire: boolean;
  readonly book: RemindBook;
  /** When to look again, or undefined when nothing will be due. */
  readonly nextAt?: number;
}

/** One look at the clock: whether a reminder goes out now (`lastMs`: when the last one did), the book after it, and when to look again. */
export function remindStep(book: RemindBook, everyMin: number, now: number, lastMs: number | undefined): RemindStep {
  const firstDue = Math.min(...[...book.values()].map((w) => remindDue(w, everyMin)));
  const floor = lastMs === undefined ? -Infinity : lastMs + REMIND_BATCH_MS;
  if (!Number.isFinite(firstDue)) return { fire: false, book };
  if (firstDue > now || floor > now) return { fire: false, book, nextAt: Math.max(firstDue, floor) };
  const next = new Map<string, Waiting>();
  for (const [k, w] of book) next.set(k, { ...w, done: slotsBy(w, everyMin, now + REMIND_BATCH_MS) });
  const after = Math.min(...[...next.values()].map((w) => remindDue(w, everyMin)));
  return { fire: true, book: next, nextAt: Number.isFinite(after) ? Math.max(after, now + REMIND_BATCH_MS) : undefined };
}

/** How long the oldest waiting request has waited, whole minutes, as the window says it: minutes below two hours, then hours and minutes. */
export function waitedFor(book: RemindBook, now: number): { hours: number; minutes: number } | undefined {
  if (book.size === 0) return undefined;
  const oldest = Math.min(...[...book.values()].map((w) => w.start));
  const all = Math.max(0, Math.floor((now - oldest) / MINUTE));
  return all < 120 ? { hours: 0, minutes: all } : { hours: Math.floor(all / 60), minutes: all % 60 };
}

/** What a reminder says (message ids and parameters only, as notifyText): one request, or how many wait and for how long the oldest has;
 *  `named` adds the agent's and machine's plain names for one request. The waiting time goes in as `waited`, for the caller to word. */
export interface RemindText extends NotifyText { waited: { hours: number; minutes: number } }
export function remindText(items: readonly NoticeItem[], book: RemindBook, how: NotifyMode, now: number): RemindText {
  const waited = waitedFor(book, now) ?? { hours: 0, minutes: 0 };
  const tag = 'agora-needs-you';
  const title = { id: 'notify-title' };
  if (items.length !== 1) return { title, body: { id: 'remind-body-many', params: { count: items.length } }, tag, waited };
  const named = notifyText(items, how).body;
  const id = named.id === 'notify-body-named-on' ? 'remind-body-named-on' : named.id === 'notify-body-named' ? 'remind-body-named' : 'remind-body';
  const params: Record<string, string> = id === 'remind-body' ? {} : { name: String(named.params.name), machine: String(named.params.machine) };
  return { title, body: { id, params }, tag, waited };
}
