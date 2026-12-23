// The audit trail (ADR-0049): who did what, where, and how it ended. The hub serves it to its owner only; this file asks for it and
// turns a row into words the page can show. Pure apart from the one fetch, which a test replaces.
import { visible } from './hidden';

// `session` is a short id of the session that did it (L16), so two windows of one person can be told apart; empty for the hub itself.
// `count`: K14, a minute of terminal input rolled up into one row stands for this many inputs.
export interface AuditRow { id: number; atMs: number; who: string; session: string; action: string; node: string; agentId: string; outcome: string; count?: number;
  /** K18: the device a decision names (the signer as the machine reported it, never verified by the hub). */
  device?: string }

/** `older`: the trail holds rows older than these, left out (F519063). */
export type AuditResult = { ok: true; rows: AuditRow[]; older: boolean } | { ok: false; reason: 'owner-only' | 'signed-out' | 'failed' };

/** The most rows the page shows; one more is asked for, so it knows whether older ones are left out. */
export const AUDIT_SHOWN = 500;

// F519062: a person's id is made of the letters and digits of their name and dashes (the hub's `Users::add`: "Ayşe K." is `ayşe-k`).
const LETTER_OR_DIGIT = /^[\p{Alphabetic}\p{N}]$/u;

/** What a person typed into Person as the id the hub made of that name (`Users::add`): trimmed, composed (a ş pasted from a Mac may
 *  be an s and a separate cedilla), ASCII letters lowered (only those, as on the hub), anything not a letter or digit a dash, dashes off
 *  both ends. Empty when no id can come of it. A second person of one name is `eda-2`: typed so, it is asked so. */
export function personId(typed: string): string {
  return [...typed.trim().normalize('NFC')]
    .map((c) => (LETTER_OR_DIGIT.test(c) ? c.replace(/[A-Z]/, (u) => u.toLowerCase()) : '-'))
    .join('')
    .replace(/^-+|-+$/g, '');
}

export async function loadAudit(token: string, who: string, fetcher: typeof fetch = (...a) => fetch(...a)): Promise<AuditResult> {
  // What was typed, as the id the hub made of that name; text no id can come of is nobody's: no rows, never everyone's.
  const id = personId(who);
  if (who.trim() && !id) return { ok: true, rows: [], older: false };
  const limit = `?limit=${AUDIT_SHOWN + 1}`;
  const query = id ? `${limit}&who=${encodeURIComponent(id)}` : limit;
  let res: Response;
  try {
    res = await fetcher(`/api/audit${query}`, { headers: { authorization: `Bearer ${token}` } });
  } catch {
    return { ok: false, reason: 'failed' };
  }
  if (res.status === 403) return { ok: false, reason: 'owner-only' };
  if (res.status === 401) return { ok: false, reason: 'signed-out' };
  if (!res.ok) return { ok: false, reason: 'failed' };
  try {
    const raw = (await res.json()) as { id: number; at_ms: number; who: string; session?: string; action: string; node: string; agent_id?: string; outcome: string; count?: number; requested_device_id?: string }[];
    // Newest first: that is what someone looking at a trail wants to see. By time, then by order of writing: a minute of terminal input
    // (K14) is written when the minute closes but says when it began, so the order of writing alone would put it above later rows.
    const rows = raw.map((r): AuditRow => ({ id: r.id, atMs: r.at_ms, who: visible(r.who), session: visible(r.session ?? ''), action: visible(r.action), node: visible(r.node), agentId: visible(r.agent_id ?? ''), outcome: visible(r.outcome),
      ...(typeof r.count === 'number' && Number.isSafeInteger(r.count) && r.count > 0 ? { count: r.count } : {}),
      ...(typeof r.requested_device_id === 'string' && r.requested_device_id ? { device: visible(r.requested_device_id) } : {}) }));
    // The hub sends the newest by order of writing: the one more asked for is the oldest written, left out.
    const older = rows.length > AUDIT_SHOWN;
    const oldest = Math.min(...rows.map((r) => r.id));
    const shown = older ? rows.filter((r) => r.id !== oldest) : rows;
    return { ok: true, rows: shown.sort((a, b) => b.atMs - a.atMs || b.id - a.id), older };
  } catch {
    return { ok: false, reason: 'failed' };
  }
}

/** The locale key for an action's name: `AgentStop` → `audit-action-agentstop`, `user.add` → `audit-action-user-add`. */
export const actionKey = (action: string): string => `audit-action-${action.replace(/[._]/g, '-').toLowerCase()}`;

/** K18: a decision the machine reported carries a mark after its outcome: `:late` (the hub's own request had failed) or `:machine`
 *  (reported by the machine: decided there, or answered after the hub restarted). Only on decision outcomes. */
export type OutcomeMark = 'late' | 'machine';
export function outcomeMark(outcome: string): OutcomeMark | undefined {
  const m = /^(allowed_once|allowed_always|denied):(late|machine)$/.exec(outcome);
  return m ? (m[2] as OutcomeMark) : undefined;
}

/** Localized outcomes for routed commands and recorded approval decisions (a K18 mark does not change the kind). */
export function outcomeKind(outcome: string): 'done' | 'sent' | 'allowed-once' | 'allowed-always' | 'denied' | 'problem' {
  if (outcomeMark(outcome)) outcome = outcome.slice(0, outcome.lastIndexOf(':'));
  switch (outcome) {
    case 'ok': return 'done';
    case 'sent': return 'sent';
    case 'allowed_once': return 'allowed-once';
    case 'allowed_always': return 'allowed-always';
    case 'denied': return 'denied';
    default: return 'problem';
  }
}
