import { createContext } from 'react';
import type { GrantAsk } from '../net/grant';

/** t-3728: give the machine `node` the owner's OK for `ask` (sign it with this device's key and send it). Absent when this window
 *  cannot: no hub link, no device key, or a person who may not change anything. */
export type GiveTypingOk = (node: string, ask: GrantAsk) => Promise<void>;
export const TypingOkContext = createContext<GiveTypingOk | undefined>(undefined);
