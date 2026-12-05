// ADR-0147 Amendment A point 5: how many Team chat messages wait unread for an agent, as its machine counts them. A neutral chip, not
// the needs-you colour: it waits on the agent, not on the person. Hidden at 0 and for an agent that is not running. The count only, never
// who sent them or what they say.
// `nested`: it sits inside a button (the agent's tile), which must stay the one stop, so it is not focusable there and says its meaning
// in its title; elsewhere it is a stop of its own with a tooltip.
import { t } from '../i18n';
import type { AgentTileModel } from '../model';

/** Whether the chip shows for `agent`. */
export function showsUnread(agent: Pick<AgentTileModel, 'unreadMessages' | 'closed'>): boolean {
  return !agent.closed && (agent.unreadMessages ?? 0) > 0;
}

/** "N unread", its full meaning as its name and tooltip. */
export function UnreadChip({ agent, nested }: { agent: Pick<AgentTileModel, 'unreadMessages' | 'closed'>; nested?: boolean }) {
  if (!showsUnread(agent)) return null;
  const count = agent.unreadMessages ?? 0;
  const full = t('agent-unread-explain', { count });
  const props = nested ? { title: full } : { tabIndex: 0, 'data-tip': full };
  return (
    <span role="img" aria-label={full} data-unread={count} className="tip ide-chip w-fit flex-none self-center justify-self-start" {...props}>
      <span aria-hidden>{t('agent-unread', { count })}</span>
    </span>
  );
}
