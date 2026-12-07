import { createContext } from 'react';
import type { GrantAsk } from '../net/grant';
import type { MachineTyping } from '../net/machineTyping';
import type { ListedGrant } from './typingGrant';

/** t-3728: give the machine `node` the owner's OK for `ask` (sign it with this device's key and send it). Absent when this window
 *  cannot: no hub link, no device key, or a person who may not change anything. */
export type GiveTypingOk = (node: string, ask: GrantAsk) => Promise<void>;
export const TypingOkContext = createContext<GiveTypingOk | undefined>(undefined);
/** t-3728: whether this window is the owner's (or an older hub's, which names no role). The owner gives any typing OK; a member's
 *  window (t-3777) gives one only for an agent in its own projects or one of those projects, so its bar offers no machine-wide choice
 *  and, for a terminal that names no agent (a machine-wide ask), asks it to have the owner allow it. */
export const TypingOwnerContext = createContext(true);

/** t-3728: a machine's grants as it lists them (shared reads, typingGrant.ts `GrantReads`) and ending one. Absent with no hub link
 *  and for a viewer (ADR-0106). */
export interface TypingGrants {
  list(machine: string): Promise<readonly ListedGrant[]>;
  end?: (machine: string, grantId: string) => Promise<void>;
  /** t-3777: the ids of this person's own devices. The chip prefers a grant one of them signed and offers Extend only for such a
   *  grant: re-signing one a member signed would make it the owner's, and its signer could no longer end it. */
  mine?: ReadonlySet<string>;
}
export const TypingGrantsContext = createContext<TypingGrants | undefined>(undefined);

/** ADR-0041 Amendment C (t-3922): what each machine last reported of how it gates typing, by machine id, with whether it is online and
 *  when it was last heard (for "last known"). A machine that has not reported is absent. Words only: the bar's asking never follows it. */
export interface MachineTypingSeen { typing: MachineTyping; online: boolean; lastSeenMs: number }
export const MachineTypingContext = createContext<ReadonlyMap<string, MachineTypingSeen>>(new Map());
