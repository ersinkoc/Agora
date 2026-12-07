import { t } from '../i18n';
import { machineTypingKey, type MachineTyping } from '../net/machineTyping';
import { ago } from '../net/time';
import { Icon } from './Icon';

/** ADR-0041 Amendment C (t-3922): the words for how a machine reports it gates typing: "This machine reports: …" while it is online,
 *  "Last known, as of <last heard>: …" while it is offline (the report held until then: the machine says each change). */
export function machineTypingText(typing: MachineTyping, online: boolean, lastSeenMs: number, now: number): string {
  const state = t(machineTypingKey(typing));
  if (online) return t('machine-typing-reported', { state });
  return lastSeenMs > 0 ? t('machine-typing-last-known', { when: ago(lastSeenMs, now), state }) : t('machine-typing-last-known-undated', { state });
}

/** The line under a machine's facts; nothing when the machine has not reported (an older one, or none since its latest link). Only
 *  words: the window's asking follows the machine's own answer, never this line, and the machine is changed on the machine itself. */
export function MachineTypingLine({ typing, online, lastSeenMs, now }: { typing?: MachineTyping; online: boolean; lastSeenMs: number; now: number }) {
  if (!typing) return null;
  return (
    <p className="flex min-w-0 items-start gap-1.5 text-xs text-muted" data-machine-typing={typing.mode}>
      <Icon name="keyboard" className="mt-px size-3.5 shrink-0" />
      <span>{machineTypingText(typing, online, lastSeenMs, now)}</span>
    </p>
  );
}
