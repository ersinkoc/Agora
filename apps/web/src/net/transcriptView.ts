// ADR-0168 (t-5520 S3): a terminal agent's conversation in a Chat view. Its machine reads the session file the agent's own tool writes and
// streams it on the same `chat.subscribe` as a chat agent's; the window offers the view only where that can work. Pure, so it is tested
// without a page.
import { createContext } from 'react';
import type { AgentTileModel } from '../model';

/** The capability a machine publishes when it serves a terminal agent's conversation from its session file. */
export const TRANSCRIPT_CAPABILITY = 'chat.transcript.v1';

/**
 * Whether the window offers a Chat view beside this terminal agent's Terminal: it runs, its machine publishes the capability, and the
 * machine said its kind has a session file it reads (`AgentKind.transcript`, from the kinds this window last asked for). An agent a
 * person started by hand inside a Shell (ADR-0094) is the Shell's kind on its machine, as for its last reply. A chat agent has its own
 * conversation already.
 */
export function offersTranscript(
  agent: Pick<AgentTileModel, 'closed' | 'machineId' | 'kind' | 'hostKind' | 'terminal'>,
  capabilities: (node: string) => readonly string[] | undefined,
  kindReads: (node: string, kind: string) => boolean,
): boolean {
  const node = agent.machineId;
  const kind = agent.hostKind ?? agent.kind;
  if (agent.closed || agent.terminal === false || !node || !kind) return false;
  return !!capabilities(node)?.includes(TRANSCRIPT_CAPABILITY) && kindReads(node, kind);
}

/** The window's answer to "does this agent have a Chat view beside its Terminal", from the App (absent in a demo or a gallery). */
export const TranscriptContext = createContext<((agent: AgentTileModel) => boolean) | undefined>(undefined);
