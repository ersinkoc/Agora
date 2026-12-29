import { useContext } from 'react';
import type { AgentTileModel } from '../model';
import { agentKind, endedWithError } from '../model';
import { t } from '../i18n';
import { useQuietMinutes, WindowCutOff } from '../net/agentLife';
import type { AgentRoleV } from '../net/team';
import { AgentAvatar, StateRing, type RingShape } from './kit';
import { shownState } from './StateBadge';

type Shown = Pick<AgentTileModel, 'state' | 'closed' | 'away' | 'interrupted' | 'exitCode' | 'life' | 'jobs'>;

function shapeOf(a: Shown, quiet: number, cutOff: boolean): RingShape {
  if (endedWithError(a)) return 'failed';
  if (a.closed && a.interrupted) return 'stopped';
  if ((a.away || cutOff) && !a.closed) return 'away';
  return quiet > 0 ? 'quiet' : a.state;
}

/** t-13513: an agent's logo in its state's ring, wherever an agent of now is listed. The ring turns while the agent works and gives signs of
 *  it, and stands still once it has been quiet for a while (net/agentLife.ts), and where the window cannot know: its machine is away, or the
 *  window's own connection is lost (then the words stay what they last were, as everywhere). Its tooltip is the state's word; `say`: no such word is drawn
 *  beside it, so the ring says it to screen readers too. */
export function StateAvatar({ agent: a, size = 's', needsYou, role, say }: { agent: AgentTileModel; size?: 's' | 'm' | 'l'; needsYou?: boolean; role?: AgentRoleV; say?: boolean }) {
  const quiet = useQuietMinutes(a);
  const shape = shapeOf(a, quiet, useContext(WindowCutOff));
  const words = quiet > 0 ? quietWords(a, quiet) : shape === 'failed' ? t('fleet-failed') : shownState(a).word ?? t(`state-${a.state}`);
  return <StateRing shape={shape} size={size} title={words}>
    <AgentAvatar agentId={a.id} accent={a.accent || 'var(--agent-slate)'} kind={agentKind(a)} size={size} needsYou={needsYou} role={role} working={shape === 'working'} />
    {say && <span className="sr-only" data-state-words="">{words}</span>}
  </StateRing>;
}

/** A terminal agent's machine does not say which tool runs, and a tool that waits is quiet for up to half an hour, so its row says "Quiet"
 *  only from then on; before that the ring stands still and its tooltip says why. */
const TERMINAL_WORDS_MIN = 30;

/** What a working agent that gives no sign is said to do: the tool that still runs, where its machine says one does (a line of `AGENT_ACTIVITY`
 *  lasts as long as its call; a plan's step is no call), else that it is quiet. */
function quietWords(a: Pick<AgentTileModel, 'activity' | 'terminal'>, minutes: number): string {
  const act = a.activity;
  if (act?.tool && !act.kind) return t('state-waiting-tool', { tool: act.tool, minutes });
  if (act?.kind && act.kind !== 'think') return t('state-doing-long', { doing: t(`activity-${act.kind}-none`), minutes });
  return t(a.terminal === false ? 'state-quiet' : 'state-quiet-tool', { minutes });
}

/** The words a row or a tile shows for a working agent that gives no sign: what it waits for, or "Quiet 4 min"; undefined while there is
 *  nothing to say. */
export function useQuietWords(agent: AgentTileModel): string | undefined {
  const quiet = useQuietMinutes(agent);
  if (quiet === 0) return undefined;
  if (agent.activity && (agent.activity.tool || (agent.activity.kind && agent.activity.kind !== 'think'))) return quietWords(agent, quiet);
  return agent.terminal === false || quiet >= TERMINAL_WORDS_MIN ? t('state-quiet-short', { minutes: quiet }) : undefined;
}

/** `useQuietWords` beside an agent's name; nothing when there are none. */
export function QuietNote({ agent, className = '' }: { agent: AgentTileModel; className?: string }) {
  const words = useQuietWords(agent);
  return words ? <span className={`max-w-[12rem] truncate ${className}`} data-quiet="" title={words}>{words}</span> : null;
}
