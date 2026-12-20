// ADR-0147 Amendment A point 5: how many Team chat messages wait unread for an agent, as its machine counts them. A neutral chip, not
// the needs-you colour: it waits on the agent, not on the person. Hidden at 0 and for an agent that is not running. The count only, never
// who sent them or what they say.
// `nested`: it sits inside a button (the agent's tile), which must stay the one stop, so it is not focusable there and says its meaning
// in its title; elsewhere it is a stop of its own with a tooltip, and with `onOpen` a button that opens Team chat at the agent's messages
// (t-2314).
import { t } from '../i18n';
import type { AgentTileModel } from '../model';

/** Whether the chip shows for `agent`. */
export function showsUnread(agent: Pick<AgentTileModel, 'unreadMessages' | 'closed'>): boolean {
  return !agent.closed && (agent.unreadMessages ?? 0) > 0;
}

/** ADR-0147 Amendment B: Team chat's unread over the agents shown: each key once (the copies of one post that several agents hold share
 *  one, on any machine), plus each agent's items past its keys (all of them from a node that sends none, those past the 64 newest). A
 *  closed agent counts nothing. Each agent's own chip still shows its own count. */
export function teamUnread(fleet: readonly Pick<AgentTileModel, 'unreadMessages' | 'unreadKeys' | 'closed'>[]): number {
  const keys = new Set<string>();
  let rest = 0;
  for (const a of fleet) {
    const count = a.closed ? 0 : a.unreadMessages ?? 0;
    if (count <= 0) continue;
    const own = a.unreadKeys ?? [];
    for (const k of own) keys.add(k);
    rest += Math.max(0, count - own.length);
  }
  return keys.size + rest;
}

type Wake = Pick<AgentTileModel, 'unreadWakeReason' | 'unreadWakeOutcome'>;

/** The latest acknowledged wake and the current estimate of why mail waits are independent. */
export function wakeDetails({ unreadWakeReason: reason, unreadWakeOutcome: outcome }: Wake): string {
  const why = reason && reason >= 1 && reason <= 5 ? t('agent-unread-why', { reason }) : '';
  return [why, outcome ? t('agent-unread-outcome', { outcome }) : ''].filter(Boolean).join('. ');
}

/** "N unread", its full meaning as its name and tooltip. */
export function UnreadChip({ agent, nested, onOpen }: { agent: Pick<AgentTileModel, 'unreadMessages' | 'closed'> & Wake; nested?: boolean; onOpen?: () => void }) {
  if (!showsUnread(agent)) return null;
  const count = agent.unreadMessages ?? 0;
  const reason = agent.unreadWakeReason;
  const explanation = t('agent-unread-explain', { count });
  const details = wakeDetails(agent);
  const full = details ? `${explanation}. ${details}` : explanation;
  // Tiles have a fixed width. Their accessible name and title carry the full explanation.
  // The chip's short words: the wake's outcome ("started" / "accepted, waiting"), with the reason beside it when there is one.
  const outcome = agent.unreadWakeOutcome;
  const label = nested ? t('agent-unread', { count })
    : outcome ? t(reason ? 'agent-unread-wake-why' : 'agent-unread-wake', { count, outcome, reason: reason ?? 0 })
    : reason ? t('agent-unread-wait', { count, reason })
    : t('agent-unread', { count });
  if (onOpen && !nested) {
    const tip = `${full}. ${t('agent-unread-open')}`;
    return (
      <button type="button" aria-label={tip} data-tip={tip} data-unread={count} onClick={onOpen}
        className="tip ide-chip w-fit flex-none self-center justify-self-start hover:text-ink">
        <span aria-hidden>{label}</span>
      </button>
    );
  }
  const props = nested ? { title: full } : { tabIndex: 0, 'data-tip': full };
  return (
    <span role="img" aria-label={full} data-unread={count} className="tip ide-chip w-fit flex-none self-center justify-self-start" {...props}>
      <span aria-hidden>{label}</span>
    </span>
  );
}
