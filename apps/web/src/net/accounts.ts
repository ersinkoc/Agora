// ADR-0134 decision 4 (M3.10): the accounts an agent kind can start with on a machine, as its owner's window sees them. The machine
// answers only the owner's signed request (`AgentAccounts`): an opaque id, the owner's label, a coarse status and whether the kind starts
// with it when nothing is chosen. Nothing here names a folder or a login.
import { useEffect, useSyncExternalStore } from 'react';
import { plainText } from './agentKinds';

export type AccountStatus = 'ready' | 'needs-login' | 'unknown' | 'unavailable';
export interface AccountRow { id: string; label: string; status: AccountStatus; chosen: boolean }

/** An account id as a machine gives it: `acct-` and 16 lowercase hex. */
export const isAccountId = (s: string): boolean => /^acct-[0-9a-f]{16}$/.test(s);

/** What a start sends as `AgentLaunch.account_id`: empty (the machine's choice, as before), an account id, or `none` (the tool's own
 * sign-in even when the machine chose an account for the kind). */
export const NONE = 'none';

// `AccountStatus` on the wire: 1 ready, 2 needs login, 3 unknown, 4 unavailable (protobufjs gives the number, or its name).
const STATUS: Record<string, AccountStatus> = {
  1: 'ready', ACCOUNT_STATUS_READY: 'ready',
  2: 'needs-login', ACCOUNT_STATUS_NEEDS_LOGIN: 'needs-login',
  3: 'unknown', ACCOUNT_STATUS_UNKNOWN: 'unknown',
  4: 'unavailable', ACCOUNT_STATUS_UNAVAILABLE: 'unavailable',
};

/** The rows of an `AgentAccountsResult`: only well-formed ids of `kind`, labels made plain and cut, at most 64, each id once. */
export function accountsOf(kind: string, list: readonly { id?: string | null; kind?: string | null; label?: string | null; status?: unknown; chosen?: boolean | null }[] | null | undefined): AccountRow[] {
  const seen = new Set<string>();
  const out: AccountRow[] = [];
  for (const a of list ?? []) {
    const id = a.id ?? '';
    if (!isAccountId(id) || (a.kind ?? '') !== kind || seen.has(id) || out.length >= 64) continue;
    seen.add(id);
    out.push({ id, label: plainText(a.label ?? '', 64) || id, status: STATUS[String(a.status)] ?? 'unknown', chosen: !!a.chosen });
  }
  return out;
}

/** The start window's sentence for `agent.account_unavailable`, by the machine's `reason` (ADR-0134): the account is not there, the kind
 * cannot keep accounts apart, confinement does not allow it here, or another reason. Nothing else is used instead, as the machine says. */
export function accountRefusal(e: unknown): string {
  const reason = typeof e === 'object' && e !== null ? (e as { params?: Record<string, string> }).params?.reason : undefined;
  switch (reason) {
    case 'missing': case 'invalid': case 'removed': return 'start-account-missing';
    case 'no_isolation': return 'start-account-no-isolation';
    case 'confined': case 'confinement': return 'start-account-confined';
    default: return 'start-account-refused';
  }
}

/** The locale key of a status, as the start window and the pane word it. */
export const statusKey = (s: AccountStatus): string => `start-account-status-${s}`;

// The labels this window has seen, by `node/account`, so an agent's pane can name its account. Filled by every list the window asked for
// (the start window's, or the pane's own once per machine and kind).
const labels = new Map<string, string>();
const asked = new Set<string>();
const listeners = new Set<() => void>();
let version = 0;
let resolver: ((node: string, kind: string) => Promise<AccountRow[]>) | undefined;

export function rememberAccounts(node: string, rows: readonly AccountRow[]): void {
  let changed = false;
  for (const r of rows) {
    if (labels.get(`${node}/${r.id}`) !== r.label) { labels.set(`${node}/${r.id}`, r.label); changed = true; }
  }
  if (changed) { version += 1; for (const l of listeners) l(); }
}

/** How the pane asks a machine for its accounts (the owner's window only; none elsewhere, which then names no account). */
export function setAccountResolver(f: ((node: string, kind: string) => Promise<AccountRow[]>) | undefined): void {
  resolver = f;
  asked.clear();
}

const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
const snapshot = () => version;

/** The label of account `id` on `node`, asking the machine once (per machine and kind) when this window has not seen it. */
export function useAccountLabel(node: string, kind: string, id: string | undefined): string | undefined {
  useSyncExternalStore(subscribe, snapshot, snapshot);
  const key = `${node}/${kind}`;
  const known = id ? labels.get(`${node}/${id}`) : undefined;
  useEffect(() => {
    if (!id || known !== undefined || !resolver || asked.has(key)) return;
    asked.add(key);
    resolver(node, kind).then((rows) => rememberAccounts(node, rows), () => undefined);
  }, [id, known, key, node, kind]);
  return known;
}

/** F518909: the labels seen in this session; a new session asks the machines again (the resolver is App's, set per connection). */
export function forgetSeenAccounts(): void {
  if (labels.size === 0 && asked.size === 0) return;
  labels.clear(); asked.clear(); version += 1;
  for (const l of listeners) l();
}

/** Tests only. */
export function forgetAccountLabels(): void {
  labels.clear(); asked.clear(); resolver = undefined; version += 1;
}
