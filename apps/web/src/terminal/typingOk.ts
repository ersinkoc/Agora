import { createContext } from 'react';
import type { GrantAsk } from '../net/grant';
import type { ListedGrant } from './typingGrant';

/** t-3728: give the machine `node` the owner's OK for `ask` (sign it with this device's key and send it). Absent when this window
 *  cannot: no hub link, no device key, or a person who may not change anything. */
export type GiveTypingOk = (node: string, ask: GrantAsk) => Promise<void>;
export const TypingOkContext = createContext<GiveTypingOk | undefined>(undefined);
/** t-3728: whether this window is the owner's (or an older hub's, which names no role). Only the owner gives the typing OK: the hub
 *  refuses a member's grant (its scope rule lists no Grant* command), so a member's bar asks it to have the owner allow it, offers no
 *  machine-wide choice, and reads no grants (agent-191, decision (b); letting a member's project grants through is t-3777). */
export const TypingOwnerContext = createContext(true);

/** t-3728: a machine's grants as it lists them (shared reads, typingGrant.ts `GrantReads`) and ending one. Absent with no hub link
 *  and for a viewer (ADR-0106). */
export interface TypingGrants {
  list(machine: string): Promise<readonly ListedGrant[]>;
  end?: (machine: string, grantId: string) => Promise<void>;
}
export const TypingGrantsContext = createContext<TypingGrants | undefined>(undefined);
