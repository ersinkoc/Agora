import { t } from '../i18n';
import { NOT_SENT } from './closeAgent';
import { refusalSentence, UNCERTAIN, type Outcome, type Refusal } from './errorText';
export const FORGET_OUTCOME: Outcome = { general: 'closed-forget-general', notDone: 'closed-forget-not-removed', uncertain: 'closed-forget-uncertain' };

/** The words of a closed agent your Agora did not remove (t-13602): its own reasons keep their frame; any other refusal says what happened,
 *  and one that may have come after the removal never says it was not removed. */
export function forgetWords(refused: string | Refusal): string {
  const refusal = typeof refused === 'string' ? { code: refused } : refused;
  const own = forgetReasonKey(refusal.code);
  if (own === 'closed-reason-other' || UNCERTAIN.has(refusal.code)) return refusalSentence(refusal, FORGET_OUTCOME);
  return t('closed-forget-failed', { reason: t(own) });
}

// Why the hub did not forget a closed agent, in words the web's own texts have (the hub's error texts are not loaded here).
export function forgetReasonKey(code: string): string {
  switch (code) {
    case 'auth.forbidden': return 'closed-reason-forbidden';
    case 'agent.running': return 'closed-reason-running';
    case 'agent.not_found': return 'closed-reason-gone';
    case NOT_SENT: return 'closed-reason-not-sent';
    default: return 'closed-reason-other';
  }
}

// Why the hub did not forget a machine (ADR-0073), in the web's own words.
export function forgetMachineReasonKey(code: string): string {
  switch (code) {
    case 'auth.forbidden': return 'forget-machine-reason-forbidden';
    case 'node.online': return 'forget-machine-reason-online';
    case 'node.unknown': return 'forget-machine-reason-gone';
    default: return 'forget-machine-reason-other';
  }
}
