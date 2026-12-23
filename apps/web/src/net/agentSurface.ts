// t-13780 (F519130): whether an agent is drawn as a terminal or as a chat, from what the window has. The hub's snapshot names only the
// terminals that are open (agora-hub drops one when it closes), so after a reload an agent whose terminal ended has none, and was drawn
// as an empty chat that invited a request it could not take, its output gone. An ended agent is now decided by what else is known,
// and when nothing is, it is `unknown`: never an empty chat.
export type Surface = 'terminal' | 'chat' | 'unknown';

export interface SurfaceSigns {
  /** A terminal of it is open, or was seen open on this page. */
  terminalSeen: boolean;
  /** It reported a chat adapter's session (modes or models). */
  chatSession: boolean;
  /** How its kind runs on its machine, when the window knows (`runsAs` of the reported level). */
  kindRuns?: 'terminal' | 'chat' | 'adapter';
  kind: string;
  running: boolean;
}

/** The order (agent-305): a known terminal; a chat adapter's session or a chat kind; a terminal kind or Shell; else unknown. A running
 *  agent keeps what it was before this change: a terminal once its terminal is known, a chat otherwise. */
export function agentSurface(s: SurfaceSigns): Surface {
  if (s.terminalSeen) return 'terminal';
  if (s.running) return 'chat';
  // An adapter kind runs as a chat (agent-305): a conversation, unless a terminal of it was seen (above).
  if (s.chatSession || s.kindRuns === 'chat' || s.kindRuns === 'adapter') return 'chat';
  if (s.kindRuns === 'terminal' || s.kind === 'shell') return 'terminal';
  return 'unknown';
}

/** Which conversation the page of an agent shown full size (Focus, the phone) is handed: its own (`chat`), a terminal agent's transcript
 *  where the window offers one (ADR-0168), or none. t-13780 (agent-305): an ended agent whose terminal this page never saw is handed its
 *  own whatever its kind turns out to be, so a list of kinds that arrives late never takes away a conversation just shown; the page
 *  decides whether it uses it (a closed agent has no Terminal/Conversation switch). */
export function pageChat(a: { terminal?: boolean; closed?: boolean; terminalEnded?: true; surfaceUnknown?: true }, offersTranscript: boolean): 'chat' | 'transcript' | undefined {
  if (a.terminal === false) return 'chat';
  if (offersTranscript) return 'transcript';
  if (a.closed && (a.terminalEnded || a.surfaceUnknown)) return 'chat';
  return undefined;
}
