// ADR-0150: "Copy last reply" for a terminal agent. The window asks the agent's machine (`AgentLastReply`) for the text of the agent's last
// reply, which the machine reads from the session file the agent writes, and shows it before anything is copied. Pure, so it is tested
// without a page.
import { useSyncExternalStore } from 'react';
import type { AgentTileModel } from '../model';

/** The capability a machine publishes when it answers `AgentLastReply`. */
export const LAST_REPLY_CAPABILITY = 'agent.last_reply.v1';

/** The machine's answer: the reply (`cut` when it was longer than the machine hands out, 256 KiB), or the refusal's code. */
export type LastReplyAnswer = { text: string; cut: boolean } | { code: string };

/**
 * Whether the window offers "Copy last reply" for this agent: it runs, its machine publishes the capability, and the machine said its kind
 * has a reply reader (`AgentKind.last_reply`, from the kinds this window last asked for). A machine that is older or another build answers
 * `agent.reply_unsupported` anyway; this only keeps the menu from offering what cannot work.
 */
export function offersLastReply(
  agent: Pick<AgentTileModel, 'closed' | 'machineId' | 'kind' | 'hostKind'>,
  capabilities: (node: string) => readonly string[] | undefined,
  kindReplies: (node: string, kind: string) => boolean,
): boolean {
  // The kind the machine runs: for an agent a person started by hand inside a Shell (ADR-0094), the Shell's, whose reader it uses.
  const node = agent.machineId;
  const kind = agent.hostKind ?? agent.kind;
  if (agent.closed || !node || !kind) return false;
  return !!capabilities(node)?.includes(LAST_REPLY_CAPABILITY) && kindReplies(node, kind);
}

/** Why there is no reply to show, as one of the web's own texts. */
export function lastReplyReasonKey(code: string): string {
  switch (code) {
    case 'agent.no_reply': return 'last-reply-none';
    case 'agent.reply_unsupported': return 'last-reply-unsupported';
    case 'agent.not_found': return 'last-reply-gone';
    case 'auth.forbidden': return 'last-reply-forbidden';
    case 'node.offline': return 'last-reply-offline';
    case 'node.timeout': return 'last-reply-timeout';
    case 'protocol.capability_missing': return 'last-reply-old';
    case 'hub.unreachable': return 'last-reply-hub';
    default: return 'last-reply-failed';
  }
}

// Which agent the dialog is open for: one at a time, for the agent whose menu or palette entry was chosen.
let asking: string | undefined;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
export const lastReplyAsk = {
  ask(id: string) { asking = id; emit(); },
  cancel() { if (asking !== undefined) { asking = undefined; emit(); } },
  get: () => asking,
  subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
};
export const useLastReplyAsk = (): string | undefined => useSyncExternalStore(lastReplyAsk.subscribe, lastReplyAsk.get, lastReplyAsk.get);
