import { createContext } from 'react';
import type { GrantAsk } from '../net/grant';

/** t-3728: give the machine `node` the owner's OK for `ask` (sign it with this device's key and send it). Absent when this window
 *  cannot: no hub link, no device key, or a person who may not change anything. */
export type GiveTypingOk = (node: string, ask: GrantAsk) => Promise<void>;
export const TypingOkContext = createContext<GiveTypingOk | undefined>(undefined);
/** t-3728: whether the bar may offer a grant for the whole machine. A member's device may be limited to projects (ADR-0049 B), and its
 *  machine refuses a machine-wide grant then, so only the owner is offered it. */
export const TypingMachineWideContext = createContext(true);
