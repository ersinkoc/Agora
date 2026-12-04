// ADR-0154: a kind's earlier conversations in a folder, as the start window offers them. The machine reads them from the files the tool
// keeps them in and answers only the owner's signed request (`AgentSessions`): the tool's own id, when it started and last changed, a
// title from the person's first message, and whether an agent of the machine holds it. Pure: the command is the caller's.
import { plainText } from './agentKinds';

/** The capability a machine publishes when it answers `AgentSessions` and starts a picked one (`AgentLaunch.resume_session_id`). */
export const SESSIONS_CAPABILITY = 'agent.sessions.v1';

/** Whether an agent of the machine holds the conversation: `running` and `still-running` cannot be started again; `interrupted` is brought
 * back by that agent's own Resume; `recent` was written to a moment ago by no agent of the machine (it may be open in another terminal). */
export type SessionState = 'none' | 'running' | 'interrupted' | 'still-running' | 'recent';
export interface SessionRow { id: string; title: string; startedAtMs: number; updatedAtMs: number; state: SessionState; agentId: string }

/** What the machine accepts as a session id (`argv_safe` on the node): a letter or digit, then letters, digits, `.`, `_`, `-`; at most 128. */
export const isSessionId = (s: string): boolean => /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(s);

// `NativeSessionOpenState` on the wire (protobufjs gives the number, or its name).
const STATE: Record<string, SessionState> = {
  1: 'none', NATIVE_SESSION_OPEN_STATE_NONE: 'none',
  2: 'running', NATIVE_SESSION_OPEN_STATE_RUNNING: 'running',
  3: 'interrupted', NATIVE_SESSION_OPEN_STATE_INTERRUPTED: 'interrupted',
  4: 'still-running', NATIVE_SESSION_OPEN_STATE_STILL_RUNNING: 'still-running',
  5: 'recent', NATIVE_SESSION_OPEN_STATE_RECENT: 'recent',
};

const num = (v: unknown): number => {
  const n = typeof v === 'number' ? v : typeof v === 'string' ? Number(v) : typeof v === 'object' && v !== null && 'toNumber' in v ? (v as { toNumber: () => number }).toNumber() : 0;
  return Number.isSafeInteger(n) && n > 0 ? n : 0;
};

type Wire = { sessionId?: string | null; title?: string | null; startedAtMs?: unknown; updatedAtMs?: unknown; openState?: unknown; openAgentId?: string | null };

/** The rows of an `AgentSessionsResult`: well-formed ids only, each once, at most 50, newest first as sent; titles made plain and cut to 80
 * characters; an agent named only for the states that have one. */
export function sessionsOf(list: readonly Wire[] | null | undefined): SessionRow[] {
  const seen = new Set<string>();
  const out: SessionRow[] = [];
  for (const s of list ?? []) {
    const id = s.sessionId ?? '';
    if (!isSessionId(id) || seen.has(id) || out.length >= 50) continue;
    seen.add(id);
    const state = STATE[String(s.openState)] ?? 'none';
    const held = state === 'running' || state === 'interrupted' || state === 'still-running';
    out.push({ id, title: plainText(s.title ?? '', 80), startedAtMs: num(s.startedAtMs), updatedAtMs: num(s.updatedAtMs), state, agentId: held ? plainText(s.openAgentId ?? '', 64) : '' });
  }
  return out;
}

/** Whether a row can be picked for a new start: not one an agent of the machine runs or holds. */
export const startable = (row: SessionRow): boolean => row.state === 'none' || row.state === 'recent';
