// What an agent without a terminal says, as the node streams it (`chat.subscribe`, ADR-0038). The text was written by a model or
// a person: it is shown as plain text, never as HTML.
import { agora } from '../gen/agora.js';
import type { PictureSource } from './chatPictures';
import { idHex } from './sentImages';

// ADR-0090: a tool call and a plan are ONE entry that the node sends again, with the same id, each time it changes; the fields below are
// set only when the node sent them (an old node sends none, and the screen is then what it was).
export type CallStatus = 'pending' | 'in_progress' | 'completed' | 'failed';
export type StepState = 'pending' | 'in_progress' | 'completed';
export type CallKind = 'read' | 'edit' | 'delete' | 'move' | 'search' | 'run' | 'think' | 'fetch' | 'other';
export type Outcome = 'pending' | 'approved' | 'denied' | 'cancelled';
export interface PlanStepLine { text: string; status?: StepState; priority?: 'high' | 'medium' | 'low' }
/** ADR-0199 Amendment A: an image a person's message carried, as the node named it: the upload id (hex), the type it decided, the size. */
export interface ChatImageLine { id: string; mime: ChatImageType; size: number }
export type ChatImageType = 'image/png' | 'image/jpeg' | 'image/gif' | 'image/webp';
const IMAGE_TYPES: readonly string[] = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] satisfies readonly ChatImageType[];
/** At most this many images go with one message (ADR-0199, the node's `PER_MESSAGE`); more is never drawn. */
export const CHAT_IMAGES_MAX = 6;

// A notice (ADR-0058) has no text: `code` and `params` say what happened and the window says it in the reader's language.
export interface ChatLine {
  id: number; atMs: number; role: 'agent' | 'user'; kind: 'text' | 'tool' | 'plan' | 'diff' | 'notice' | 'thought' | 'permission'; text: string; path: string; code?: string; params?: Record<string, string>;
  callId?: string; callKind?: CallKind; status?: CallStatus; locations?: { path: string; line: number }[]; output?: string; outputCut?: boolean; startedMs?: number; endedMs?: number;
  steps?: PlanStepLine[]; queued?: boolean; approvalId?: string; outcome?: Outcome;
  images?: ChatImageLine[]; // ADR-0199 Amendment A: only on a person's text entry, at most 6, each a 16-byte id and one of the four types
  always?: boolean; // ADR-0101: `permission_always`, the approved answer was one the agent remembers
  // #908, the window's own (never from the node): a queued prompt seen to be sent while this window followed the stream; the id of the
  // newest agent entry held then, unless its time already puts it after the send. Breaks ties within a millisecond.
  sentAfter?: number;
}
export interface EarlierChatPage {
  lines: ChatLine[];
  more: boolean;
  archiveVersion: Uint8Array;
}

export interface ChatSource {
  /** The saved session is fetched separately from the live subscription and its scrollback. */
  earlier?(beforeId: number, archiveVersion: Uint8Array): Promise<EarlierChatPage>;
  /** `onRefused` (t-13964): each time the machine refuses the subscription, with its code; the source goes on asking as before. */
  connect(onLines: (lines: ChatLine[], replace: boolean) => void, onRefused?: (code: string) => void): { close(): void };
  /** ADR-0089 decision 4 (M3.3): the entries older than `beforeId` from the node's transcript, oldest first, and whether older ones
   *  remain. Absent where nothing older can be asked for (a demo, a gallery). */
  older?(beforeId: number): Promise<{ lines: ChatLine[]; more: boolean }>;
  /** ADR-0199 Amendment C: the pictures its entries name; asked of a machine that offers `chat.image_read.v1` only. */
  pictures?: PictureSource;
}

/** Whether an entry is the first a conversation can hold, so nothing older can be asked for: a chat agent's ids start at 1, and a
 *  terminal agent's are places in its session file (ADR-0168), whose first piece the node numbers from the file's start, 2^40
 *  (the ADR's amendment of 2026-12-11). An older node numbers it by its place, and the reader's first ask finds nothing. */
export const startsConversation = (id: number): boolean => id <= 1 || id === 2 ** 40;

const KINDS: readonly ChatLine['kind'][] = ['text', 'text', 'tool', 'plan', 'diff', 'notice', 'thought', 'permission'];
// `ToolKind` (1..10, ACP's names), `ToolStatus` (1..4), `PlanPriority` and `PermissionOutcome`: 0 and anything a newer node adds read as "not said".
const CALL_KINDS: readonly (CallKind | undefined)[] = [undefined, 'read', 'edit', 'delete', 'move', 'search', 'run', 'think', 'fetch', 'other', 'other'];
const STATUSES: readonly (CallStatus | undefined)[] = [undefined, 'pending', 'in_progress', 'completed', 'failed'];
const PRIORITIES: readonly (PlanStepLine['priority'])[] = [undefined, 'high', 'medium', 'low'];
const OUTCOMES: readonly (Outcome | undefined)[] = [undefined, 'pending', 'approved', 'denied', 'cancelled'];
const ms = (n: { toString(): string } | number | null | undefined): number => Number(n?.toString() ?? 0) || 0;

/** ADR-0090: a `ToolKind` as the window names it; 0 and anything a newer node adds read as "not said". */
export function callKindOf(kind: number | null | undefined): CallKind | undefined {
  return CALL_KINDS[kind ?? 0];
}

export function chatLine(e: agora.v1.ChatEntry.$Properties): ChatLine {
  const line: ChatLine = {
    id: Number(e.entryId?.toString() ?? 0),
    atMs: Number(e.atMs?.toString() ?? 0),
    role: e.role === agora.v1.ChatRole.CHAT_ROLE_USER ? 'user' : 'agent',
    kind: KINDS[e.kind ?? 0] ?? 'text',
    text: e.text ?? '',
    path: e.path ?? '',
  };
  if (line.kind === 'notice') {
    line.code = e.code ?? '';
    line.params = { ...(e.params ?? {}) };
  }
  // ADR-0090. Only what is there is set, so an entry from an old node reads exactly as before.
  if (e.callId) line.callId = e.callId;
  const ck = CALL_KINDS[e.toolKind ?? 0];
  if (ck) line.callKind = ck;
  const st = STATUSES[e.status ?? 0];
  if (st) line.status = st;
  if (e.paths?.length) {
    const places = e.paths.map((p) => ({ path: p.path ?? '', line: p.line ?? 0 })).filter((p) => p.path);
    if (places.length) line.locations = places;
  }
  if (e.output) line.output = e.output;
  if (e.outputTruncated) line.outputCut = true;
  if (ms(e.startedMs)) line.startedMs = ms(e.startedMs);
  if (ms(e.endedMs)) line.endedMs = ms(e.endedMs);
  if (e.planSteps?.length) {
    line.steps = e.planSteps.map((p): PlanStepLine => {
      const s = STATUSES[p.status ?? 0];
      const pr = PRIORITIES[p.priority ?? 0];
      return { text: p.text ?? '', ...(s && s !== 'failed' ? { status: s } : {}), ...(pr ? { priority: pr } : {}) };
    });
  }
  if (e.queued) line.queued = true;
  // ADR-0199 Amendment A: the window holds them to the node's own bounds, whatever an entry says.
  if (line.role === 'user' && line.kind === 'text' && e.attachments?.length) {
    const images = e.attachments
      .filter((a) => a.attachmentId?.length === 16 && IMAGE_TYPES.includes(a.mime ?? ''))
      .slice(0, CHAT_IMAGES_MAX)
      .map((a): ChatImageLine => ({ id: idHex(a.attachmentId!), mime: a.mime as ChatImageType, size: Number(a.size?.toString() ?? 0) }));
    if (images.length) line.images = images;
  }
  if (e.approvalId) line.approvalId = e.approvalId;
  const oc = OUTCOMES[e.permissionOutcome ?? 0];
  if (oc) line.outcome = oc;
  if (e.permissionAlways) line.always = true;
  return line;
}

// The locale id of a notice: `adapter.turn_failed` → `notice-adapter-turn_failed`. Codes are dotted lowercase words (the node drops
// anything else), so the id is always a valid Fluent id.
export const noticeKey = (code: string): string => `notice-${code.replace(/\./g, '-')}`;

type TranslateNotice = (id: string, args?: Record<string, string>, errors?: Error[]) => string;

// An unknown notice or one missing a required field gets a general message with a separate disclosure for its code. Parameters
// are passed as plain strings (a stderr tail is the agent's text, shown as text). `exit_code` and `stderr_tail` are optional on the wire.
export function noticeMessage(line: ChatLine, tr: TranslateNotice): string | undefined {
  const code = line.code ?? '';
  const args = { exit_code: '?', stderr_tail: '', detail: '', rpc_code: '', restarts: '?', ...(line.params ?? {}) };
  // #902: the node leaves the exit code out when it does not know it; the give-up then says none (never `?`, never an invented one).
  // F519067: a node now drops each prompt it could not send with a notice of its own, so one is the usual count: said in the singular.
  const id = code === 'adapter.gave_up' && line.params?.exit_code === undefined ? 'notice-adapter-gave_up-no_code'
    : code === QUEUE_DROPPED && line.params?.count === '1' ? 'notice-adapter-queue_dropped-one' : noticeKey(code);
  const errors: Error[] = [];
  const said = tr(id, args, errors);
  return said === id || errors.length ? undefined : said;
}

export function noticeText(line: ChatLine, tr: TranslateNotice): string {
  return noticeMessage(line, tr) ?? tr('notice-other');
}

// The fields that change in place; a repeat that differs in none of them says nothing new.
const SAME_KEYS: readonly (keyof ChatLine)[] = ['role', 'text', 'kind', 'path', 'code', 'approvalId', 'callId', 'status', 'callKind', 'output', 'outputCut', 'startedMs', 'endedMs', 'queued', 'outcome', 'always', 'atMs', 'sentAfter'];
function same(a: ChatLine, b: ChatLine): boolean {
  return SAME_KEYS.every((k) => a[k] === b[k]) && JSON.stringify(a.steps) === JSON.stringify(b.steps) && JSON.stringify(a.locations) === JSON.stringify(b.locations) && JSON.stringify(a.params) === JSON.stringify(b.params)
    // ADR-0199 Amendment A: the node names a given message's images in place, a new version of the same entry.
    && JSON.stringify(a.images) === JSON.stringify(b.images);
}

/** The most entries a window holds per conversation. The node keeps 500; a hostile or buggy stream of new ids cannot make this grow. */
export const MAX_LINES = 5000;

// `held` is sorted by id (appended in order, inserted in place), so an entry is found by binary search: no per-chunk index to rebuild.
function find(list: readonly ChatLine[], id: number): { at: number; found: boolean } {
  let lo = 0, hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if ((list[mid] as ChatLine).id < id) lo = mid + 1; else hi = mid;
  }
  return { at: lo, found: lo < list.length && (list[lo] as ChatLine).id === id };
}

/** The newest `cap` entries, and how many older ones were left out (the window says "earlier entries are not loaded"). */
export function trimLines(lines: ChatLine[], cap = MAX_LINES): { lines: ChatLine[]; dropped: number } {
  return lines.length > cap ? { lines: lines.slice(lines.length - cap), dropped: lines.length - cap } : { lines, dropped: 0 };
}

// Adds new lines after the ones already held. An entry the node sends again with the same id (a tool call or a plan that changed, a
// queued prompt that was sent) REPLACES the held one in its place (ADR-0090): the transcript has one row for it, never two, and nothing
// moves but that row. A repeat that changes nothing keeps the held object, so nothing redraws. An id that is not held is NEVER dropped: a
// newer one is appended, an older one (ids that restarted after the node did, a late frame) goes in its place by id. A snapshot replaces
// the whole held set instead (the caller). Each entry costs a binary search, not a rebuilt index.
export function mergeLines(held: readonly ChatLine[], incoming: readonly ChatLine[]): ChatLine[] {
  let out: ChatLine[] | undefined;
  for (const l of incoming) {
    const cur = out ?? held;
    const last = cur.length ? (cur[cur.length - 1] as ChatLine).id : 0;
    if (l.id > last) { out ??= [...held]; out.push(l); continue; }
    const { at, found } = find(cur, l.id);
    if (found) {
      const old = cur[at] as ChatLine;
      // A fast reply can reach the window before the update that says its prompt was sent.
      const sentAfter = old.queued && !l.queued && l.role === 'user' ? sentAfterId(cur, l.atMs) : old.sentAfter;
      const next = sentAfter !== undefined && l.sentAfter === undefined ? { ...l, sentAfter } : l;
      if (same(old, next)) continue;
      out ??= [...held];
      out[at] = next;
    } else {
      out ??= [...held];
      out.splice(at, 0, l);
    }
  }
  return out ?? (held as ChatLine[]);
}

/** What is held after a new snapshot (a reconnect brings one, with the newest entries only): the snapshot, below the older pages the person
 *  had loaded when it joins them, that is when its first entry is held (the same id and time). One that does not join replaces them all, as
 *  there would be a hole between, and one whose ids restarted is another conversation. */
export function rejoin(held: readonly ChatLine[], snapshot: readonly ChatLine[]): ChatLine[] {
  const first = snapshot[0];
  if (!first) return [];
  const { at, found } = find(held, first.id);
  return found && at > 0 && (held[at] as ChatLine).atMs === first.atMs ? [...held.slice(0, at), ...snapshot] : [...snapshot];
}

function sentAfterId(list: readonly ChatLine[], sentAt: number): number | undefined {
  for (let i = list.length - 1; i >= 0; i--) {
    const line = list[i] as ChatLine;
    if (line.role === 'user') continue;
    // If the stream is already past the send, use the same time ordering as a reload (ordered in transcript.ts).
    // For a tie or a missing time, keep the order witnessed by this window (#908).
    return sentAt > 0 && line.atMs > sentAt ? undefined : line.id;
  }
  return 0;
}

// ADR-0090: prompts waiting behind a turn. A queued user entry waits until the node sends the same entry again without the flag, or
// says it will not send it: the schema has no way to remove an entry, so the notice `adapter.queue_dropped` does. Since #908 it names
// the entries it drops (`entries`, ids joined by commas) and only those read "not sent" (one failed send among several waiting prompts
// drops one). A notice without `entries` (an older node) covers every queued entry older than it, as before.
export const QUEUE_DROPPED = 'adapter.queue_dropped';
// t-17018: a waiting prompt was on its way in the second its node ended, so nobody knows whether the agent has it. Its entry stays.
export const PROMPT_UNSURE = 'adapter.prompt_unsure';
export function notSentIds(lines: readonly ChatLine[]): Set<number> {
  const out = new Set<number>();
  let before = 0; // an older node's notice: every queued entry with a smaller id
  for (const l of lines) {
    if (l.kind !== 'notice' || l.code !== QUEUE_DROPPED) continue;
    const named = l.params?.entries;
    if (named === undefined) { before = l.id; continue; }
    for (const part of named.split(',')) { const id = Number(part); if (Number.isSafeInteger(id) && id > 0) out.add(id); }
  }
  if (before) for (const l of lines) if (l.role === 'user' && l.queued && l.id < before) out.add(l.id);
  return out;
}
export function queueState(lines: readonly ChatLine[]): { waiting: ChatLine[]; notSent: Set<number> } {
  const dropped = notSentIds(lines);
  const waiting: ChatLine[] = [];
  const notSent = new Set<number>();
  for (const l of lines) {
    if (l.role !== 'user' || !l.queued) continue;
    if (dropped.has(l.id)) notSent.add(l.id); else waiting.push(l);
  }
  return { waiting, notSent };
}

// ADR-0090: whether anything on this conversation shows that its node speaks the rich form (capability `chat.rich`). The window cannot
// read a node's capabilities (the snapshot carries none), so it goes by what the node sent: a call with an id or a status, a thought, a
// plan with steps, a permission record, a queued prompt.
export const isRich = (lines: readonly ChatLine[]): boolean => lines.some((l) => l.callId !== undefined || l.status !== undefined || l.kind === 'thought' || l.kind === 'permission' || l.steps !== undefined || l.queued === true);

// #908 (RM-44): whether the composer still says "Waiting for this turn to end." after the person's prompt was queued, from what is held
// now (no latch): while a prompt of theirs waits; and, until their entry has arrived at all (`arrived`: a user entry newer than what was
// held at the send; the answer to the send can come first), while the agent works. Once it arrived and none waits, no.
export function queuedNote(sent: string | undefined, waiting: number, arrived: boolean, working: boolean): boolean {
  if (sent !== 'queued') return false;
  return waiting > 0 || (!arrived && working);
}
