// ADR-0196 (D2): a real browser runs in an agent's process tree on its machine. The machine says it when it starts and when it
// ends, and the hub keeps it with the agent (`AgentSnapshot.browsers`, t-11594), so a window opened later has it too. The window keeps what
// the machine said (which agent's tree, the browser's family, whether it draws a window, its DevTools port) and lets go of it exactly
// when the hub does: a machine that agreed with the hub says nothing again after a lost link.

export interface OpenBrowser {
  node: string;
  /** `<node>/<agent>`. */
  agentId: string;
  /** The machine's own name for it (`b-3`), never a process id. */
  browserId: string;
  kind: 'chromium' | 'firefox' | 'webkit';
  /** It draws a window, so it is on that machine's screen where nobody sees it. */
  headed: boolean;
  /** The loopback port of its `--remote-debugging-port`; 0 when it has none. */
  devtoolsPort: number;
  /** The machine's reading of its `--remote-allow-origins` (the origins, separated by commas; `*` for all); empty when absent. Data. */
  allowOrigins: string;
  atMs: number;
}

/** How many browsers a window keeps (a machine says at most 4 per agent). */
export const MAX_BROWSERS = 256;

const num = (v: unknown) => (typeof v === 'number' ? v : Number(v ?? 0) || 0);

type SeenWire = { agentId?: string | null; browserId?: string | null; kind?: unknown; headed?: boolean | null; devtoolsPort?: unknown; allowOrigins?: unknown };
type GoneWire = { agentId?: string | null; browserId?: string | null };

// `kind` arrives as the enum's name (protobuf JSON) or its number; anything else is no browser kind this window knows.
const KINDS: Record<string, OpenBrowser['kind']> = { BROWSER_KIND_CHROMIUM: 'chromium', 1: 'chromium', BROWSER_KIND_FIREFOX: 'firefox', 2: 'firefox', BROWSER_KIND_WEBKIT: 'webkit', 3: 'webkit' };

const sameBrowser = (b: OpenBrowser, node: string, agent: string, id: string) => b.node === node && b.agentId === `${node}/${agent}` && b.browserId === id;
const wellFormed = (agent: string, id: string) => !!agent && !agent.includes('/') && !!id && id.length <= 64;

/** A machine's `--remote-allow-origins` words kept as data: 1 to 256 visible ASCII characters, else nothing (the machine says none of
 *  anything else; a longer or odder one is not its word). */
export function visibleOrigins(v: unknown): string {
  return typeof v === 'string' && v.length <= 256 && /^[\x21-\x7e]*$/.test(v) ? v : '';
}

/**
 * Whether Preview may offer to look at this browser's DevTools (ADR-0196 D3): a Chromium with a DevTools port whose allowed origins
 * hold `*`, as a whole comma-separated word. A browser refuses a DevTools WebSocket whose `Origin` is not on that list, and the origin
 * the forward carries is the preview's own (another port of the hub, or the desktop app's loopback mirror, known only after opening),
 * so only `*` is certain to work; an exact origin waits until it can be measured (follow-ups). The words are only compared, never built
 * into an address or a pattern. `*` lets any page the person visits drive that browser: View may be offered for it, never suggested.
 */
export function devtoolsViewable(b: OpenBrowser): boolean {
  if (b.kind !== 'chromium' || b.devtoolsPort < 1) return false;
  return b.allowOrigins.split(',').some((w) => w === '*');
}

/** `list` with the browser a machine said; the same machine, agent and id replaces what it held (a repeat, or a port that showed up
 *  later). A shape that is not a browser is dropped: a machine's words are shown, so an unknown kind or a bad port is no browser. */
export function applyBrowserSeen(list: readonly OpenBrowser[], producer: string, wire: SeenWire | undefined, atMs: number): OpenBrowser[] {
  const agent = String(wire?.agentId ?? '');
  const id = String(wire?.browserId ?? '');
  const kind = KINDS[String(wire?.kind ?? '')];
  if (!kind || !wellFormed(agent, id)) return [...list];
  const port = num(wire?.devtoolsPort);
  const b: OpenBrowser = { node: producer, agentId: `${producer}/${agent}`, browserId: id, kind, headed: !!wire?.headed, devtoolsPort: port >= 1 && port <= 65535 ? port : 0, allowOrigins: visibleOrigins(wire?.allowOrigins), atMs };
  return [...list.filter((x) => !sameBrowser(x, producer, agent, id)), b].slice(-MAX_BROWSERS);
}

/** `list` without the browser a machine said ended. */
export function applyBrowserGone(list: readonly OpenBrowser[], producer: string, wire: GoneWire | undefined): OpenBrowser[] {
  const agent = String(wire?.agentId ?? '');
  const id = String(wire?.browserId ?? '');
  return list.filter((x) => !sameBrowser(x, producer, agent, id));
}

/** `list` without the browsers of a machine whose node started, or of an agent that started or ended (`<node>/<agent>`). */
export function dropBrowsersOf(list: readonly OpenBrowser[], of: string): OpenBrowser[] {
  return list.filter((b) => b.node !== of && b.agentId !== of);
}

/** The browsers of an agent in a snapshot, oldest first as the hub keeps them. It says no times: they count as older than any heard
 *  live, so none is new (Preview's mark) and the newest stays the one Close ends. `agentId` is the hub-wide id, here and in each. */
export function browsersFromSnapshot(list: readonly OpenBrowser[], node: string, agentId: string, wires: readonly SeenWire[]): OpenBrowser[] {
  return wires.reduce((l: OpenBrowser[], w, i) => applyBrowserSeen(l, node, { ...w, agentId: agentId.slice(node.length + 1) }, i + 1), [...list]);
}
