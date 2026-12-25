// t-577 (ADR-0047): how an agent's run is confined, in the window's words, and a quiet note when its machine now confines its kind
// more than the run was started with: a new start applies it, nothing restarts by itself (that would end the person's running work).
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { confinesMoreOnRestart, kindWords, visible } from '../net/view';
import { Tipped } from './Tip';

/** How the run is confined, never more than its machine closes: "no network" is "no internet" where local sockets stay open (t-10728). */
export const confinedWords = (a: Pick<AgentTileModel, 'confinement' | 'leavesOpen'>) => (a.confinement === 'worktree' ? 'agent-confined-worktree'
  : a.confinement === 'worktree-offline' ? (a.leavesOpen?.offlineSockets ? 'agent-confined-no-internet' : 'agent-confined-offline') : undefined);

/** "Confined to its folder" (and ", no network"), with the restart note in its tooltip and name when a new start would confine more, and
 *  that it is no wall where the machine leaves local sockets open (ADR-0083 Amendment B). */
export function ConfinedChip({ agent, nested }: { agent: Pick<AgentTileModel, 'confinement' | 'confinementOnRestart' | 'leavesOpen' | 'kind' | 'state'>; nested?: boolean }) {
  const key = confinedWords(agent);
  const more = confinesMoreOnRestart(agent.confinement, agent.confinementOnRestart);
  if (!key && !more) return null;
  const note = [key && agent.leavesOpen?.localSockets && t('agent-confined-mistakes'),
    more && t('agent-confined-restart', { kind: visible(kindWords(agent.kind ?? '')) })].filter(Boolean).join(' ');
  const label = key ? t(key) : t('agent-confined-none');
  const full = note ? `${label}. ${note}` : label;
  return (
    <Tipped text={full} nested={nested} role="img" aria-label={full} data-confined={agent.confinement} data-confines-more={more || undefined}
      className="tip ide-chip w-fit flex-none self-center justify-self-start">
      <span aria-hidden>{label}{more ? ' · ' : ''}{more && <span className="text-muted">{t('agent-confined-restart-short')}</span>}</span>
    </Tipped>
  );
}
