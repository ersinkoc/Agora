// The messages between the window and a plugin's frame (ADR-0114 decision 3; docs/ux/plugins.md, "Messages"). Version 1.
//
// Frame → window (every message is `{ agora: 1, type, … }`):
//   boot                          the host's loader in the frame is ready for the plugin's files (once)
//   read    { id, cap }           one answer for a capability
//   watch   { id, cap }           an answer now and an `update` each time it changes, until `unwatch`
//   unwatch { id }
//   open    { id, panel, agent }  open one of its own panels beside its pane (`pane.open`); `agent` an agent id or null (Amendment B)
//   focus   { id, agent }         bring an agent the person can see to the front (`agent.focus`)
//   prepare { id, agent, text }   write a message into a chat agent's box, for the person to read and send (`prompt.prepare`)
//   status  { id, text, icon?, tone? }  keep or clear the host-drawn segment (Amendment C)
//   notice  { id, text, icon? }         ask the host to show a notice (Amendment C)
// Window → frame:
//   load    { plugin, panel, granted, entry, scheme, lang, dir, files }   the checked files (once, in answer to `boot`)
//   result  { id, ok: true, data } | { id, ok: false, error }   error: not-granted | unknown-capability | unavailable | too-many
//                                                               an action's: not-granted | no-gesture | busy | unavailable | no-room | too-fast | bad-text
//                                                               (`data` is null for an action taken)
//   update  { id, data }
//   command { command }                                         the person ran one of the plugin's own commands (palette or key, B6)
//
// The window takes a message only from a frame it made (by `event.source`, as an opaque frame's origin is "null"), at most RATE per
// second (with a burst of BURST), only a plain object of a known type with exactly its fields, a capability name at most MAX_CAP long.
// Anything else is ignored and counted, without serialising or walking it, and stops the frame (STOP_AFTER_RATE).
import { type ActionCapability, type Capability, type PresentationCapability, type ReadCapability, isReadCapability } from './capabilities';
import { hasHidden } from '../net/hidden';

export const PROTOCOL_VERSION = 1;
export const RATE = 20;
export const BURST = 40;
export const MAX_WATCHES = 16;
/** Actions (Amendment B): at most one a second per frame, with a burst of two, on top of the message rate. */
export const ACTION_RATE = 1;
export const ACTION_BURST = 2;
/** The longest panel id and agent id an action may name (B2); longer is `size`, which stops the frame (the loader refuses first). */
export const MAX_PANEL = 40;
export const MAX_AGENT = 128;
/** The longest message a plugin may prepare (B2). */
export const MAX_PREPARED = 4096;
export const MAX_STATUS_TEXT = 32;
export const MAX_NOTICE_TEXT = 120;
const MAX_PRESENTATION_OPTION = 32;
export const PRESENTATION_ICONS = ['check', 'clock', 'gauge', 'branch', 'terminal', 'code', 'upload', 'download', 'puzzle'] as const;
export type PresentationIcon = (typeof PRESENTATION_ICONS)[number];
export type StatusTone = 'neutral' | 'working' | 'done';
/** B3/B6: after the window sends `command`, the frame may take one action for this long (a command's turn). */
export const COMMAND_TURN_MS = 2000;
/** B6: `command` reaches one frame at most this many times a second (a held key runs a command once). */
export const COMMAND_RATE = 4;
/** A frame is stopped at its first malformed or oversized message (of no known type or shape, or a field over its bound): reading a
 *  message costs the window as much as the frame put in it (bounded only by memory), and the window's own loader never sends such a
 *  message, so a working plugin is never stopped. Well-formed messages over the rate are not read and only dropped, until this many,
 *  then the frame is stopped too (each one still costs the window the browser's copy of it). */
export const STOP_AFTER_RATE = BURST;

export type Inbound =
  | { type: 'boot' }
  | { type: 'safe-key' }
  | { type: 'read'; id: number; cap: string }
  | { type: 'watch'; id: number; cap: string }
  | { type: 'unwatch'; id: number }
  | { type: 'open'; id: number; panel: string; agent: string | null }
  | { type: 'focus'; id: number; agent: string }
  | { type: 'prepare'; id: number; agent: string; text: string }
  | { type: 'status'; id: number; text: string | null; icon?: string; tone?: string }
  | { type: 'notice'; id: number; text: string; icon?: string };
export type ReadError = 'not-granted' | 'unknown-capability' | 'unavailable' | 'too-many';
/** Why an action was not taken (B2): not allowed; not during the person's turn with this frame; the window is busy with a decision; no
 *  such panel or an agent this plugin cannot show (an unknown id and a hidden one answer the same); the layout is full; over the rate. */
export type ActionError = 'not-granted' | 'no-gesture' | 'busy' | 'unavailable' | 'no-room' | 'too-fast' | 'bad-text';
export type PresentationError = 'not-granted' | 'busy' | 'unavailable' | 'too-fast' | 'bad-text' | 'bad-icon';
export type Outbound =
  | { agora: 1; type: 'load'; plugin: { id: string; name: string; version: string }; panel: string; granted: readonly Capability[]; entry: string; scheme: 'dark' | 'light'; lang: string; dir: 'ltr' | 'rtl'; files: { name: string; type: string; bytes: Uint8Array }[] }
  | { agora: 1; type: 'result'; id: number; ok: true; data: unknown }
  | { agora: 1; type: 'result'; id: number; ok: false; error: ReadError | ActionError | PresentationError }
  | { agora: 1; type: 'update'; id: number; data: unknown }
  | { agora: 1; type: 'command'; command: string }
  | { agora: 1; type: 'link'; text: string; pattern_id: string };

/** Why a frame's message was ignored: of no known type or shape, too long, or over the rate. (One from no frame of this window is
 *  counted by the router as a stray.) */
export type DropReason = 'type' | 'size' | 'rate';
export type Counts = Record<DropReason, number>;
export const noCounts = (): Counts => ({ type: 0, size: 0, rate: 0 });

const isId = (v: unknown): v is number => typeof v === 'number' && Number.isInteger(v) && v >= 0 && v <= Number.MAX_SAFE_INTEGER;

/** The most fields an inbound message has; a message with more is refused before anything else is read from it. */
const MAX_KEYS = 6;
/** The longest capability name a message may carry (every name is far shorter). */
export const MAX_CAP = 64;

/** Only a plain object is read at all: a typed array, a Map, a Blob or anything else that is not `{ … }` is refused without walking
 *  or measuring it (a 16 MB array would otherwise be serialised to be measured, and the window would stall on it). */
export const isPlainObject = (v: unknown): v is Record<string, unknown> => {
  if (typeof v !== 'object' || v === null) return false;
  const proto = Object.getPrototypeOf(v);
  return proto === Object.prototype || proto === null;
};

/** The field names of a plain object, or undefined when it has more than MAX_KEYS (the scan stops there). */
function fewKeys(m: Record<string, unknown>): string[] | undefined {
  const keys: string[] = [];
  for (const k in m) {
    if (!Object.prototype.hasOwnProperty.call(m, k)) continue;
    keys.push(k);
    if (keys.length > MAX_KEYS) return undefined;
  }
  return keys.sort();
}

/** A message's type and fields, or why it is refused: `type` for anything that is not exactly one of the inbound messages, `size` for
 *  one of the right shape with a field longer than its bound. Cheap whatever is sent: no serialising, no walking past MAX_KEYS fields. */
export function classify(data: unknown): Inbound | 'type' | 'size' {
  if (!isPlainObject(data)) return 'type';
  const keys = fewKeys(data)?.join(',');
  if (keys === undefined || data.agora !== PROTOCOL_VERSION) return 'type';
  switch (data.type) {
    case 'boot': return keys === 'agora,type' ? { type: 'boot' } : 'type';
    case 'safe-key': return keys === 'agora,type' ? { type: 'safe-key' } : 'type';
    case 'read':
    case 'watch':
      if (keys !== 'agora,cap,id,type' || !isId(data.id) || typeof data.cap !== 'string') return 'type';
      return data.cap.length > MAX_CAP ? 'size' : { type: data.type, id: data.id, cap: data.cap };
    case 'unwatch': return keys === 'agora,id,type' && isId(data.id) ? { type: 'unwatch', id: data.id } : 'type';
    case 'open':
      if (keys !== 'agent,agora,id,panel,type' || !isId(data.id) || typeof data.panel !== 'string' || (data.agent !== null && typeof data.agent !== 'string')) return 'type';
      return data.panel.length > MAX_PANEL || (data.agent !== null && data.agent.length > MAX_AGENT) ? 'size' : { type: 'open', id: data.id, panel: data.panel, agent: data.agent };
    case 'focus':
      if (keys !== 'agent,agora,id,type' || !isId(data.id) || typeof data.agent !== 'string') return 'type';
      return data.agent.length > MAX_AGENT ? 'size' : { type: 'focus', id: data.id, agent: data.agent };
    case 'prepare':
      if (keys !== 'agent,agora,id,text,type' || !isId(data.id) || typeof data.agent !== 'string' || typeof data.text !== 'string') return 'type';
      return data.agent.length > MAX_AGENT || data.text.length > MAX_PREPARED ? 'size' : { type: 'prepare', id: data.id, agent: data.agent, text: data.text };
    case 'status':
    case 'notice': {
      const { id, type, text, icon, tone } = data;
      const optionalIcon = Object.hasOwn(data, 'icon');
      const optionalTone = type === 'status' && Object.hasOwn(data, 'tone');
      if (keys !== `agora,${optionalIcon ? 'icon,' : ''}id,text,${optionalTone ? 'tone,' : ''}type`
          || !isId(id) || (optionalIcon && typeof icon !== 'string') || (optionalTone && typeof tone !== 'string')) return 'type';
      if (typeof text !== 'string' && (type !== 'status' || text !== null)) return 'type';
      if ((text?.length ?? 0) > (type === 'status' ? MAX_STATUS_TEXT : MAX_NOTICE_TEXT)
          || (typeof icon === 'string' && icon.length > MAX_PRESENTATION_OPTION)
          || (typeof tone === 'string' && tone.length > MAX_PRESENTATION_OPTION)) return 'size';
      const fields = { id, ...(typeof icon === 'string' ? { icon } : {}) };
      return type === 'status'
        ? { type, text, ...fields, ...(typeof tone === 'string' ? { tone } : {}) }
        : { type, text: text as string, ...fields };
    }
    default: return 'type';
  }
}

/** A message's type and fields, or undefined for anything that is not exactly one of the inbound messages within its bounds. */
export function parseInbound(data: unknown): Inbound | undefined {
  const m = classify(data);
  return typeof m === 'string' ? undefined : m;
}

/** A token bucket: RATE messages a second, BURST at once. `now` is in milliseconds. */
export function rateLimiter(rate = RATE, burst = BURST) {
  let tokens = burst;
  let at: number | undefined;
  return (now: number): boolean => {
    if (at !== undefined) tokens = Math.min(burst, tokens + ((now - at) / 1000) * rate);
    at = now;
    if (tokens < 1) return false;
    tokens -= 1;
    return true;
  };
}

/** What a capability answers for a frame's read or watch: "not granted" for one the person did not grant, "unknown capability" for a
 *  name that is not a read capability (an action's name included: it has nothing to read), before anything is read. */
export function gate(cap: string, granted: readonly Capability[]): { ok: true; cap: ReadCapability } | { ok: false; error: ReadError } {
  if (!isReadCapability(cap)) return { ok: false, error: 'unknown-capability' };
  if (!granted.includes(cap)) return { ok: false, error: 'not-granted' };
  return { ok: true, cap };
}

/** The capability an action message needs (B1). */
export type ActionMessage = Extract<Inbound, { type: 'open' | 'focus' | 'prepare' }>;
export const actionCapability = (m: ActionMessage): ActionCapability => (m.type === 'open' ? 'pane.open' : m.type === 'focus' ? 'agent.focus' : 'prompt.prepare');

/** Text the window will not put in a message box (B5, `bad-text`): nothing at all, a control character other than a new line or a tab
 *  (a carriage return included), an invisible or direction-changing character (zero-width, bidi overrides and isolates: the one list of
 *  hidden characters), half of a surrogate pair, or a leading command sign. The person sees exactly what would be sent.
 *
 *  The command signs: ACP defines only slash commands (`/name`, which can switch a mode or end the agent: `/exit`), and the window's own
 *  composer acts on `/exit` and `/quit`. A chat adapter that wraps a tool made for a terminal may still honour that tool's other prefixes
 *  (in Claude Code `!` runs a shell command and `#` writes to memory), and the window cannot know which adapter does. So a leading `!` and
 *  `#` are refused as well: a plugin loses little (it can start its text with a word), and a prefix never turns a prepared prompt into a
 *  command. */
export const COMMAND_SIGNS = ['/', '!', '#'] as const;
export function badText(text: string): boolean {
  const head = text.trimStart();
  return text.trim() === '' || hasHidden(text) || /\p{Cs}/u.test(text) || COMMAND_SIGNS.some((c) => head.startsWith(c));
}
/** Whether the person allowed this action capability. */
export const actionGranted = (cap: ActionCapability, granted: readonly Capability[]): boolean => granted.includes(cap);

export type PresentationMessage = Extract<Inbound, { type: 'status' | 'notice' }>;
export type PresentationText = { text: string; icon?: PresentationIcon };
export type StatusSegment = PresentationText & { tone: StatusTone };
export const presentationCapability = (m: PresentationMessage): PresentationCapability => m.type === 'status' ? 'status.show' : 'notice.show';

/** Strip the transport fields and return only checked, host-renderable data. */
export function checkedPresentation(m: PresentationMessage):
  | { type: 'status'; segment: StatusSegment | null }
  | { type: 'notice'; notice: PresentationText }
  | 'bad-text' | 'bad-icon' {
  const { text, icon } = m;
  if (text !== null && (!text.trim() || hasHidden(text) || /[\p{Cc}\p{Cs}]/u.test(text))) return 'bad-text';
  if (icon !== undefined && !(PRESENTATION_ICONS as readonly string[]).includes(icon)) return 'bad-icon';
  const mark = icon === undefined ? {} : { icon: icon as PresentationIcon };
  if (m.type === 'notice') return { type: 'notice', notice: { text: m.text, ...mark } };
  const tone = m.tone ?? 'neutral';
  if (tone !== 'neutral' && tone !== 'working' && tone !== 'done') return 'bad-text';
  return { type: 'status', segment: text === null ? null : { text, ...mark, tone } };
}

/** One frame's filter: nothing from a stopped frame, then the rate (a message over it is not read), then the shape, which is
 *  cheap whatever is sent. Nothing is serialised to be measured: a message of the right shape is at most a few hundred bytes. */
/** Why a frame was stopped: it sent a message the window cannot read (of no known type or shape, or too big), or too many. */
export type StopReason = 'unreadable' | 'rate';
export function frameFilter(clock: () => number = () => Date.now(), onFlood: (reason: StopReason) => void = () => {}) {
  const counts = noCounts();
  const allow = rateLimiter();
  return {
    counts,
    /** Whether the frame must be stopped: a malformed or oversized message, or STOP_AFTER_RATE over the rate. */
    get flooding() { return counts.type + counts.size > 0 || counts.rate >= STOP_AFTER_RATE; },
    /** `read` gives the message's data. It is called only after the rate allows the message: a browser copies a message's data out
     *  only when it is read, so a message over the rate costs the window nothing. */
    take(read: () => unknown): Inbound | undefined {
      // A stopped frame's messages still queued are never read: its host takes the frame away a moment later, and every read would
      // copy what the frame put in the message into the window.
      if (counts.type + counts.size > 0 || counts.rate >= STOP_AFTER_RATE) { counts.rate++; return undefined; }
      if (!allow(clock())) { if (++counts.rate === STOP_AFTER_RATE) onFlood('rate'); return undefined; }
      const m = classify(read());
      if (typeof m !== 'string') return m;
      counts[m]++;
      onFlood('unreadable');
      return undefined;
    },
  };
}
export type FrameFilter = ReturnType<typeof frameFilter>;

/** Where messages from frames arrive. Every frame registers its own window; a message whose `source` is none of them is ignored and
 *  counted, so a page, an extension or another frame cannot speak for a plugin. */
export function messageRouter() {
  const frames = new Map<unknown, { filter: FrameFilter; on: (m: Inbound) => void }>();
  const strays = { count: 0 };
  return {
    strays,
    add(source: unknown, filter: FrameFilter, on: (m: Inbound) => void) {
      frames.set(source, { filter, on });
      return () => { if (frames.get(source)?.on === on) frames.delete(source); };
    },
    /** Handles one `message` event. Returns whether it was taken. */
    receive(e: { source: unknown; data: unknown }): boolean {
      const f = e.source ? frames.get(e.source) : undefined;
      if (!f) { strays.count++; return false; }
      const m = f.filter.take(() => e.data);
      if (!m) return false;
      f.on(m);
      return true;
    },
    get size() { return frames.size; },
  };
}
export type MessageRouter = ReturnType<typeof messageRouter>;
