// F518909: what one person's session leaves in this window's memory, outside React (module stores), forgotten in one place: when the
// session ends (App's connection effect's cleanup: Lock, a refused session, another hub), and what can still arrive late again when the next
// one starts. Never over a
// dropped link of the same session (the effect does not run again then). Drafts have their own guard (`draftsCleared`, F518903) and stay
// out of this list, as do this tab's UI state and this browser's preferences. `sessionMemory.test.ts` lists every module-level store of
// `net/` and `components/` with what it is, and fails for one it does not know.
import { askColour } from '../components/ColourChoice';
import { askAgentLook } from '../components/AgentLookChoice';
import { clearInstructions } from '../readyAgent/instruction';
import { forgetBoardAsks } from '../components/boardQuery';
import { forgetRestartSent } from '../components/CloseAgent';
import { forgetSeenAccounts } from './accounts';
import { closeAsk } from './closeAgent';
import { copyRefused } from './copyRefused';
import { savedFile } from './desktopSaved';
import { forgetGiveSupport, giveAsk } from './give';
import { resetHandOns } from './handingOn';
import { idleLine } from './idleLine';
import { resetInstalls } from './installing';
import { lastReplyAsk } from './lastReply';
import { forgetFoldedIds } from './projectIds';
import { forgetPictures } from './chatPictures';
import { forgetSent } from './sentImages';
import { forgetSkipCapable } from './skipApproval';
import { forgetRoleStarts } from './teamStart';

/** Each store's forgetting. `late`: also when the next session starts, for what can still arrive after the session ended (a late answer,
 *  an upload, a refused copy) or belongs to the connection; the rest are asks the person left open, forgotten only when the session ends,
 *  so an ask made as the window opens (before App's connection effect, which runs after its children's) is never lost. */
export const SESSION_RESETS: readonly { reset: () => void; late: boolean }[] = [
  // What was heard of machines and answered here belongs to one connection.
  { reset: forgetSkipCapable, late: true },
  { reset: forgetGiveSupport, late: true },
  // F518906: the work the person before had going (the status bar's installs and hand-ons).
  { reset: resetInstalls, late: true },
  { reset: resetHandOns, late: true },
  // F518907, F518909: asks they left open (Give to an agent; Close agent, which the next person would confirm under their own name; its
  // restart plan; the last reply; the board's query, Add task and Open task).
  { reset: () => giveAsk.cancel(), late: false },
  { reset: () => closeAsk.cancel(), late: false },
  { reset: forgetRestartSent, late: false },
  { reset: () => lastReplyAsk.cancel(), late: false },
  { reset: forgetBoardAsks, late: false },
  { reset: () => askColour(undefined), late: false },
  { reset: () => askAgentLook(), late: false },
  // F518908: the text of a copy the browser refused them (shown to be copied by hand: it may be a secret), and the desktop app's last
  // saved file.
  { reset: () => copyRefused.close(), late: true },
  { reset: () => savedFile.close(), late: true },
  // t-17930: which agents its line says are idle.
  { reset: idleLine.close, late: true },
  // F518909: their machines' account labels, the thumbnails of the images they sent, the agents they started for a role.
  { reset: forgetSeenAccounts, late: true },
  // t-18968: the names of their projects.
  { reset: forgetFoldedIds, late: true },
  { reset: forgetSent, late: true },
  { reset: forgetPictures, late: true },
  { reset: forgetRoleStarts, late: true },
  { reset: clearInstructions, late: true },
];

/** `end`: the session ended (all of it). `start`: the next one starts (only what can arrive late). One that throws does not stop the others. */
export function forgetSession(when: 'end' | 'start' = 'end', resets: readonly { reset: () => void; late: boolean }[] = SESSION_RESETS): void {
  for (const { reset, late } of resets) {
    if (when === 'start' && !late) continue;
    try { reset(); } catch { /* the next one still runs */ }
  }
}
