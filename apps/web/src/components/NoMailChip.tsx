// ADR-0175 decision 6 (t-6332 slice C): "Can't receive mail" for a running agent its machine says nothing can reach (`reach` `none`:
// no mesh tool, no hook, no ready rule), so a person sees why messages to it wait unread. A neutral chip, as the unread one: it is
// about the agent, not a question for the person. Hidden for any other reach, an unknown word and an agent that is not running.
// `nested`: inside a button (the agent's tile), so not a stop of its own; its meaning is its title there.
import { t } from '../i18n';
import type { AgentTileModel } from '../model';

/** Whether the chip shows for `agent`. */
export function showsNoMail(agent: Pick<AgentTileModel, 'meshReach' | 'closed'>): boolean {
  return !agent.closed && agent.meshReach?.reach === 'none';
}

/** Why it cannot be reached, in the UI's words (a reason the window does not know reads as the general one). */
export function noMailWhy(agent: Pick<AgentTileModel, 'meshReach'>): string {
  return t('agent-no-mail-explain', { reason: agent.meshReach?.reason || 'other' });
}

export function NoMailChip({ agent, nested }: { agent: Pick<AgentTileModel, 'meshReach' | 'closed'>; nested?: boolean }) {
  if (!showsNoMail(agent)) return null;
  const why = noMailWhy(agent);
  const props = nested ? { title: why } : { tabIndex: 0, 'data-tip': why };
  return (
    <span role="img" aria-label={`${t('agent-no-mail')}. ${why}`} data-no-mail="" className="tip ide-chip w-fit flex-none self-center justify-self-start" {...props}>
      <span aria-hidden>{t('agent-no-mail')}</span>
    </span>
  );
}

/** t-6402: "Wakes on mail" shows for a closed agent its machine says a message may start again (reach `resume`: its run ended by
 *  itself and is kept for mail a while). */
export function showsWakesOnMail(agent: Pick<AgentTileModel, 'meshReach' | 'closed'>): boolean {
  return !!agent.closed && agent.meshReach?.reach === 'resume';
}

/** t-6402: a neutral chip, as "Can't receive mail" is; `nested` inside the card's button, so its meaning is its title there. */
export function WakesOnMailChip({ agent, nested }: { agent: Pick<AgentTileModel, 'meshReach' | 'closed'>; nested?: boolean }) {
  if (!showsWakesOnMail(agent)) return null;
  const why = t('agent-wakes-on-mail-explain');
  const props = nested ? { title: why } : { tabIndex: 0, 'data-tip': why };
  return (
    <span role="img" aria-label={`${t('agent-wakes-on-mail')}. ${why}`} data-wakes-on-mail="" className="tip ide-chip w-fit flex-none self-center justify-self-start" {...props}>
      <span aria-hidden>{t('agent-wakes-on-mail')}</span>
    </span>
  );
}

/** ADR-0175 decision 6: Team's words for how mail reaches a member's live run (`AgentSnapshot.mesh_reach`); none for a word the window
 *  does not know, or no word at all. "Waiting for mail" is an agent standing at the end of its turn, so it shows only while the agent
 *  is idle or finished: beside "Working" or "Needs you" it would contradict the state (agent-224's review), and then no word shows. */
export function reachWords(agent: Pick<AgentTileModel, 'meshReach' | 'state'> | undefined): string | undefined {
  switch (agent?.meshReach?.reach) {
    case 'waiting': return agent.state === 'idle' || agent.state === 'finished' ? t('team-reach-waiting') : undefined;
    case 'wake': return t('team-reach-wake');
    case 'unread': return t('team-reach-unread');
    case 'none': return t('agent-no-mail');
    default: return undefined;
  }
}
