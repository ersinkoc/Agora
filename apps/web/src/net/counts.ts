// t-11050 (ADR-0024 Amendment C, S1; audit finding 9): one rule for the two numbers every screen shows, so the status bar, Home, the
// phone's Machines page and a machine's page agree. Machines: how many are online of all known. Agents: those not closed.
import { t } from '../i18n';

/** The machines' count in words: "3 machines online" when all known are online, else "2 of 3 machines online". */
export function machinesOnlineWords(machines: readonly { online: boolean }[]): string {
  const online = machines.filter((m) => m.online).length;
  return online === machines.length ? t('machines-online', { count: online }) : t('shell-machines-online-of', { online, count: machines.length });
}

/** The agents to count: every one not closed, on any machine. */
export const countedAgents = <A extends { closed?: boolean }>(agents: readonly A[]): A[] => agents.filter((a) => !a.closed);
