// t-577 (ADR-0047): how an agent's run is confined, in the window's words, and a quiet note when its machine now confines its kind
// more than the run was started with: a new start applies it, nothing restarts by itself (that would end the person's running work).
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { confinesMoreOnRestart, kindWords, visible } from '../net/view';

const words = (c: AgentTileModel['confinement']) => (c === 'worktree' ? 'agent-confined-worktree' : c === 'worktree-offline' ? 'agent-confined-offline' : undefined);

/** "Confined to its folder" (and ", no network"), with the restart note in its tooltip and name when a new start would confine more. */
export function ConfinedChip({ agent, nested }: { agent: Pick<AgentTileModel, 'confinement' | 'confinementOnRestart' | 'kind' | 'state'>; nested?: boolean }) {
  const key = words(agent.confinement);
  const more = confinesMoreOnRestart(agent.confinement, agent.confinementOnRestart);
  if (!key && !more) return null;
  const note = more ? t('agent-confined-restart', { kind: visible(kindWords(agent.kind ?? '')) }) : '';
  const label = key ? t(key) : t('agent-confined-none');
  const full = note ? `${label}. ${note}` : label;
  const props = nested ? { title: full } : { tabIndex: 0, 'data-tip': full };
  return (
    <span role="img" aria-label={full} data-confined={agent.confinement} data-confines-more={more || undefined}
      className="tip ide-chip w-fit flex-none self-center justify-self-start" {...props}>
      <span aria-hidden>{label}{more ? ' · ' : ''}{more && <span className="text-muted">{t('agent-confined-restart-short')}</span>}</span>
    </span>
  );
}
