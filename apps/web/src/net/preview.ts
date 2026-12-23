// ADR-0088: previews of an agent's local web server, as the window sees them. A forward is opened on a machine with this device's
// signature (`preview-action-v1`, vectors in schema/fixtures/signing/preview-action-v1.json); the hub gives its opener an entry ticket
// for the forward's own origin (a port of the hub's: ADR-0088 Amendment A), and the frame trades it for a cookie there.
import { devtoolsViewable, type OpenBrowser } from './browsers';
import { toHex, type Device } from './approval';
import { t } from '../i18n';
import { refusalSentence, UNCERTAIN, type Outcome, type Refusal } from './errorText';

const enc = new TextEncoder();
const field = (x: string) => `${enc.encode(x).length}:${x}`;

/** The signed bytes of a `preview.open` sent through the hub (`agora_protocol::preview_signing`). */
export function previewOpenMessage(node: string, port: number, expiresSeconds: number, nonce: string, expiresAtMs: number): Uint8Array {
  return Uint8Array.from([...enc.encode('preview-action-v1'), 0,
    ...enc.encode(field(node) + field('open') + field(String(port)) + field(String(expiresSeconds)) + field(nonce) + field(String(expiresAtMs)))]);
}

/** The `PreviewAuthorization` an open carries, signed by this device for two minutes. */
export async function signPreviewOpen(device: Device, node: string, port: number, expiresSeconds: number, now = Date.now()) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = now + 120_000;
  const message = previewOpenMessage(node, port, expiresSeconds, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** One forward as a machine announced or listed it. */
export interface Forward {
  node: string;
  id: string;
  port: number;
  openedMs: number;
  endsMs: number;
  /** The device that opened it (`owner`: on the machine itself). */
  creator: string;
}

/** "My app is on port N", from an agent or its machine: a card with an Open button, never an open. The note is the agent's words. */
export interface PreviewSuggestion {
  node: string; agentId: string; port: number; note: string; atMs: number;
  /** ADR-0196 (B): a card for an agent's loopback open, whose own line (with Preview) is in the agent's pane: the "Started a server"
   *  line leaves it out. */
  fromOpen?: boolean;
  /** ADR-0196 (D3): the port is an agent's browser's DevTools port that this window can look at (View on the agent's browser line). The
   *  card says it controls that browser. */
  browser?: boolean;
}

/**
 * ADR-0196 (D3): an agent's browser's DevTools port among the suggestions. A port of a browser this window can look at
 * (`devtoolsViewable`) gets the card's "controls that browser" marker, with a card of its own when the machine suggested none. Any other
 * card stays as it was: nothing the person could open is taken away. The list is the window's live browsers, so a browser that ended
 * (`BrowserGone`) takes its card with it.
 */
export function withBrowserPorts(list: readonly PreviewSuggestion[], browsers: readonly OpenBrowser[]): PreviewSuggestion[] {
  const ports = browsers.filter(devtoolsViewable);
  if (ports.length === 0) return [...list];
  const isPort = (s: { node: string; port: number }, b: OpenBrowser) => s.node === b.node && s.port === b.devtoolsPort;
  const out = list.map((s) => (ports.some((b) => isPort(s, b)) ? { ...s, browser: true } : s));
  for (const b of ports) {
    if (!out.some((s) => isPort(s, b))) out.push({ node: b.node, agentId: b.agentId, port: b.devtoolsPort, note: '', atMs: b.atMs, browser: true });
  }
  return out;
}

/** How many suggestions a machine shows before "N more" (t-11655: a machine whose agents ran many test servers showed a wall of them). */
export const SUGGESTIONS_PER_MACHINE = 5;

/**
 * The suggestions of agents that still run: an agent that ended took its servers with it, so a card for one is a dead port. A card
 * whose agent this window does not know (a machine's own notice names none, or the agent is not listed yet) stays.
 */
export function ofRunningAgents(list: readonly PreviewSuggestion[], running: (agentId: string) => boolean | undefined): PreviewSuggestion[] {
  return list.filter((s) => !s.agentId || running(s.agentId) !== false);
}

/**
 * Newest first, at most `per` for each machine (all of them for a machine in `expanded`), and how many each machine left out. A
 * machine's cards stay together, the machine with the newest card first, so its "N more" can follow its last card.
 */
export function newestPerMachine(list: readonly PreviewSuggestion[], per: number, expanded: ReadonlySet<string>): { shown: PreviewSuggestion[]; hidden: Map<string, number> } {
  const newest = [...list].sort((a, b) => b.atMs - a.atMs);
  const taken = new Map<string, number>();
  const hidden = new Map<string, number>();
  const shown: PreviewSuggestion[] = [];
  for (const s of newest) {
    const n = taken.get(s.node) ?? 0;
    if (n < per || expanded.has(s.node)) { shown.push(s); taken.set(s.node, n + 1); }
    else hidden.set(s.node, (hidden.get(s.node) ?? 0) + 1);
  }
  const order = [...new Set(shown.map((s) => s.node))];
  shown.sort((a, b) => order.indexOf(a.node) - order.indexOf(b.node));
  return { shown, hidden };
}

type ForwardWire = { forwardId?: string | null; port?: number | null; openedAtMs?: unknown; expiresAtMs?: unknown; creator?: string | null; state?: number | null };
const num = (v: unknown) => (typeof v === 'number' ? v : Number(v ?? 0) || 0);

/** A forward from its wire form; `undefined` when it is not open (a `PreviewChanged` that says it ended) or cannot be read. */
export function forwardOf(node: string, f: ForwardWire | null | undefined): Forward | undefined {
  if (!f?.forwardId || f.state !== 1) return undefined;
  const port = num(f.port);
  if (port < 1 || port > 65535) return undefined;
  return { node, id: f.forwardId, port, openedMs: num(f.openedAtMs), endsMs: num(f.expiresAtMs), creator: f.creator ?? '' };
}

/** The forwards of one machine after a `PreviewChanged`: an open one is added or replaced, an ended one taken out. */
export function applyForward(list: readonly Forward[], node: string, f: ForwardWire | null | undefined): Forward[] {
  const rest = list.filter((x) => !(x.node === node && x.id === f?.forwardId));
  const open = forwardOf(node, f);
  return open ? [...rest, open] : rest;
}

/** Where the frame goes to enter a forward: the hub's own host, the forward's port, the ticket (single use, 60 s). */
export function entryUrl(hostname: string, port: number, ticket: string): string {
  const host = hostname.includes(':') && !hostname.startsWith('[') ? `[${hostname}]` : hostname;
  return `https://${host}:${port}/.agora-preview/enter?t=${encodeURIComponent(ticket)}`;
}

/** The forward's origin, for paths typed in the address. */
export function originUrl(hostname: string, port: number, path: string): string {
  const host = hostname.includes(':') && !hostname.startsWith('[') ? `[${hostname}]` : hostname;
  const p = path.startsWith('/') ? path : `/${path}`;
  return `https://${host}:${port}${p}`;
}

/** What the hub answered to an entry: the port and the ticket, or the stable code (and reason) of a refusal. */
export type EntryResult = { ok: true; port: number; ticket: string } | { ok: false; code: string; reason: string };

/** The forward's page through the desktop app's loopback mirror (ADR-0194), for paths typed in the address. */
export function mirrorUrl(port: number, path: string): string {
  return `http://127.0.0.1:${port}${path.startsWith('/') ? path : `/${path}`}`;
}

/** Asks the hub for an entry ticket (`POST /api/preview/enter`), with the session's bearer token. `mirrored`: the desktop app's window,
 * which enters through a loopback mirror (ADR-0194). */
export async function askEntry(token: string, node: string, forward: string, fetcher: typeof fetch = fetch, mirrored = false): Promise<EntryResult> {
  try {
    const r = await fetcher('/api/preview/enter', {
      method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
      body: JSON.stringify(mirrored ? { node, forward, mirrored: true } : { node, forward }),
    });
    const j = (await r.json().catch(() => ({}))) as Record<string, unknown>;
    if (r.ok && typeof j.port === 'number' && typeof j.ticket === 'string') return { ok: true, port: j.port, ticket: j.ticket };
    return { ok: false, code: typeof j.code === 'string' ? j.code : r.status === 401 ? 'auth.unauthenticated' : 'unavailable', reason: typeof j.reason === 'string' ? j.reason : '' };
  } catch {
    return { ok: false, code: 'unavailable', reason: '' };
  }
}

export const PREVIEW_OUTCOME: Outcome = { general: 'preview-error-other', notDone: 'preview-not-opened', uncertain: 'preview-uncertain' };
export const PREVIEW_CLOSE_OUTCOME: Outcome = { general: 'preview-close-failed', notDone: 'preview-not-closed', uncertain: 'preview-close-uncertain' };

const CLOSE_TOO: ReadonlySet<string> = new Set(['preview-error-untrusted', 'preview-error-unknown', 'preview-error-old']);

/** What the preview pane shows went wrong: its key, the refusal behind it if any, and whether the person asked to close it. */
export interface PreviewError { readonly key: string; readonly refusal?: Refusal; readonly closing?: boolean }

/** The words of a refused open or close (t-13602): its own where it has them, else what happened. Opening again changes nothing on the
 *  machine, so an open that may have gone through says to open it again once the machine answers; a close says it may still be open. */
export function previewWords(e: PreviewError, machine: string): string {
  const o = e.closing ? PREVIEW_CLOSE_OUTCOME : PREVIEW_OUTCOME;
  // A close keeps only the table's rows that are true for it too (agent-305): the device is not trusted, the preview has ended, the machine
  // is too old; the rest of the table is about opening.
  const tableFits = !e.closing || CLOSE_TOO.has(e.key);
  if (e.refusal && (e.key === 'preview-error-other' || !tableFits || UNCERTAIN.has(e.refusal.code))) return refusalSentence(e.refusal, o, machine || undefined);
  return t(e.key, { machine });
}

/** The locale key of an entry's or an open's refusal. */
export function previewErrorKey(code: string, reason = ''): string {
  if (code === 'preview.unavailable' && reason === 'no_origin') return 'preview-error-no-origin';
  if (code === 'preview.port_refused') return reason === 'node_port' ? 'preview-error-node-port' : reason === 'privileged' ? 'preview-error-privileged' : reason === 'denied' ? 'preview-error-denied' : reason === 'not_loopback' ? 'preview-error-not-listening' : 'preview-error-port';
  const known: Record<string, string> = {
    'preview.unknown': 'preview-error-unknown', 'preview.expired': 'preview-error-unknown', 'preview.limit': 'preview-error-limit',
    'auth.forbidden': 'preview-error-forbidden', 'approval.signature_invalid': 'preview-error-untrusted', 'node.policy_denied': 'preview-error-untrusted',
    'protocol.capability_missing': 'preview-error-old', 'node.offline': 'preview-error-offline',
  };
  return known[code] ?? 'preview-error-other';
}
