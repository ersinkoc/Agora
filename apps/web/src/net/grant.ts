// A machine can ask for the owner's permission before it lets this window drive its agents (ADR-0041). The permission is a
// grant: ECDSA P-256 over the exact message the node rebuilds (crates/agora-node/src/grants.rs `signed_message`), for one
// scope and a short time. The private key never leaves the browser.
import type { Device } from './approval';

export const GRANT_TTL_MS = 60 * 60 * 1000;
/** The longest grant a machine takes (crates/agora-node/src/grants.rs `MAX_TTL_MS`). */
export const MAX_GRANT_TTL_MS = 8 * 60 * 60 * 1000;
/** Kept under that longest, so a browser clock a few minutes ahead of the machine's (the node allows one minute) still lands. */
const CLOCK_MARGIN_MS = 5 * 60 * 1000;

export function signedGrantMessage(nodeId: string, grantId: string, scope: string, commands: string[], expiresAtMs: number): Uint8Array {
  const enc = new TextEncoder();
  const parts = ['agora-grant-v1', nodeId, grantId, scope, commands.join(','), String(expiresAtMs)];
  const out: number[] = [];
  parts.forEach((p, i) => {
    if (i > 0) out.push(0);
    out.push(...enc.encode(p));
  });
  return Uint8Array.from(out);
}

// `agentSetMode` is `agent.set_mode` on the wire.
export function commandName(key: string): string {
  if (key === 'localTaskReviewDecide') return 'board.local_review.decide';
  const words = key.replace(/([A-Z])/g, ' $1').toLowerCase().split(' ');
  return `${words[0]}.${words.slice(1).join('_')}`;
}

// What the dialog says it allows (#810): one kind per refused command, so the question is exactly what gets signed.
export type GrantKind = 'typing' | 'prompt' | 'stop' | 'interrupt' | 'settings' | 'resize' | 'watch' | 'start' | 'task' | 'other';

export interface GrantAsk {
  scope: string;
  commands: string[];
  kind: GrantKind;
  /** How long the grant holds; an hour when not said, never more than [`MAX_GRANT_TTL_MS`] less a clock margin of 5 minutes. */
  ttlMs?: number;
}

const AGENT_KINDS: { [key: string]: GrantKind | undefined } = {
  agentPrompt: 'prompt',
  agentSetMode: 'settings',
  agentSetModel: 'settings',
  agentSetConfig: 'settings',
  agentCancelTurn: 'interrupt',
  agentStop: 'stop',
  terminalInput: 'typing',
  terminalResize: 'resize',
  // Watching a terminal or following a conversation names its agent: a grant for that agent, not for the machine.
  terminalSubscribe: 'watch',
  chatSubscribe: 'watch',
  // ADR-0095: giving a board task claims it for one agent and prompts that agent: a grant for that agent, not for the machine.
  taskDispatch: 'task',
};


// What to ask the owner for, given the command the node refused: that command and nothing else (a grant for stopping an agent does
// not let this window type into it). One agent for an agent command, one project for starting, and the
// whole machine only for what names neither.
export function grantFor(body: Record<string, unknown>, chatAgent?: (agentId: string) => boolean): GrantAsk | undefined {
  const key = Object.keys(body).find((k) => body[k] !== undefined && k !== 'idempotencyKey');
  if (!key) return undefined;
  const name = commandName(key);
  const inner = (body[key] ?? {}) as { agentId?: string; terminalId?: string; projectId?: string };
  if (key === 'agentPromptBoundStatus') return undefined;
  // ADR-0199 (t-11708): an image for a terminal agent is gated as typing into it on the node (agent-249, agent-258): the window asks for the
  // typing OK the pane's own keys use, so one Allow covers both. An image for a chat agent (`chatAgent`, its node's own id) is gated by
  // that agent's prompt right (grants.rs: an `agent.prompt` grant covers its upload and the prompt that names it), so the composer's
  // question is the prompt's, never "Allow typing": one Allow covers the images and the message.
  if (key === 'agentAttach') {
    if (!inner.agentId) return undefined;
    return chatAgent?.(inner.agentId)
      ? { scope: `agent:${inner.agentId}`, commands: ['agent.prompt'], kind: 'prompt' }
      : { scope: `agent:${inner.agentId}`, commands: ['terminal.input'], kind: 'typing' };
  }
  if (key === 'agentPromptBound') {
    return inner.agentId ? { scope: `agent:${inner.agentId}`, commands: [name], kind: 'prompt' } : undefined;
  }
  const agentKind = AGENT_KINDS[key];
  if (agentKind) {
    const agent = inner.agentId || (inner.terminalId?.startsWith('t-') ? inner.terminalId.slice(2) : '');
    // No agent to name: the question is the machine-wide one, since that is the scope signed.
    return agent ? { scope: `agent:${agent}`, commands: [name], kind: agentKind } : { scope: 'node', commands: [name], kind: 'other' };
  }
  if (key === 'agentStart' && inner.projectId) return { scope: `project:${inner.projectId}`, commands: [name], kind: 'start' };
  if (key === 'localTaskReviewDecide' && inner.projectId) return { scope: `project:${inner.projectId}`, commands: [name], kind: 'other' };
  return { scope: 'node', commands: [name], kind: 'other' };
}

export function newGrantId(): string {
  return `gr-${Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, '0')).join('')}`;
}

export async function signGrant(
  device: Device,
  nodeId: string,
  ask: GrantAsk,
  now: number,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<{ grantId: string; scope: string; commands: string[]; expiresAtMs: number; signerDeviceId: string; signature: Uint8Array }> {
  const grantId = newGrantId();
  const expiresAtMs = now + Math.min(Math.max(ask.ttlMs ?? GRANT_TTL_MS, 1), MAX_GRANT_TTL_MS - CLOCK_MARGIN_MS);
  const sig = await subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    device.keys.privateKey,
    signedGrantMessage(nodeId, grantId, ask.scope, ask.commands, expiresAtMs) as BufferSource,
  );
  return { grantId, scope: ask.scope, commands: ask.commands, expiresAtMs, signerDeviceId: device.id, signature: new Uint8Array(sig) };
}
