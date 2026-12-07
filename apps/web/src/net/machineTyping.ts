// ADR-0041 Amendment C (t-3922): how a machine reports it gates typing into its agents (its newest `NodeTyping`, `NodeSnapshot.typing`).
// A report, never the gate: the window's asking follows only the machine's own refusal (`approval.grant_required`), never this.
// Pure: no React.

import { agora } from '../gen/agora.js';

export type MachineTypingMode = 'asks' | 'free' | 'team' | 'unread';

/** Why a machine cannot read its policy, for the codes this window has words for; any other code reads as the general one. */
export type MachineTypingReason = 'policy.unreadable' | 'policy.signed_commands_unparseable';

export interface MachineTyping { mode: MachineTypingMode; reason?: MachineTypingReason }

const MODES: Partial<Record<number, MachineTypingMode>> = {
  [agora.v1.NodeTypingMode.NODE_TYPING_MODE_ASKS]: 'asks',
  [agora.v1.NodeTypingMode.NODE_TYPING_MODE_FREE]: 'free',
  [agora.v1.NodeTypingMode.NODE_TYPING_MODE_TEAM]: 'team',
  [agora.v1.NodeTypingMode.NODE_TYPING_MODE_UNREAD]: 'unread',
};
const REASONS: readonly MachineTypingReason[] = ['policy.unreadable', 'policy.signed_commands_unparseable'];

/** A report as the window keeps it; `undefined` for none or one that says nothing (`UNSPECIFIED`, or a mode this build does not know).
 *  The reason is kept only for `UNREAD` and only as a code this window knows: the string itself never reaches the screen. */
export function machineTypingOf(t: agora.v1.NodeTyping.$Properties | null | undefined): MachineTyping | undefined {
  const mode = t ? MODES[t.mode ?? 0] : undefined;
  if (!mode) return undefined;
  const reason = mode === 'unread' ? REASONS.find((r) => r === t?.reason) : undefined;
  return reason ? { mode, reason } : { mode };
}

/** The Fluent key of the words for a report: an unknown reason code reads as "cannot be read". */
export function machineTypingKey(t: MachineTyping): string {
  if (t.mode !== 'unread') return `machine-typing-${t.mode}`;
  return t.reason === 'policy.signed_commands_unparseable' ? 'machine-typing-unread-line' : 'machine-typing-unread';
}
