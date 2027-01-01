import { t } from '../i18n';
import { replaceHidden } from '../net/hidden';

/** ADR-0065: who asks to pair. A machine wants to join; a browser on another machine wants to sign in. */
export interface PairRequestModel {
  id: string;
  kind: 'machine' | 'browser';
  /** The machine's name, or the browser's summary (`Chrome · macOS`). */
  name: string;
  /** A machine's system as it reports it (`windows`, `macos`, `linux`); empty or absent when unknown, and for a browser. */
  os?: string;
  /** The address the request came from, as the hub saw it. */
  address: string;
  /** The number both screens show (ADR-0065 decision 4): 6 digits. */
  number: string;
  /** A browser that sent its device key (ADR-0067 Amendment A5.2): what the card can also trust. Absent for a machine and for a browser that sent none. */
  device?: { deviceId: string; name: string; publicKey: Uint8Array };
}

/** ADR-0065: a sign-in that waits for the owner's approval, as the browser sees it. */
export interface SignInApprovalModel {
  number: string;
  /** This browser's device fingerprint, when it sent its key with the request (A5.2): the owner compares it on the card. */
  fingerprint?: string;
  state: 'waiting' | 'denied' | 'expired';
}

/** The 6-digit number as `482 193`, read in two halves the way the other screen shows it; anything else as given. */
export function formatPairNumber(n: string): string {
  return /^\d{6}$/.test(n) ? `${n.slice(0, 3)} ${n.slice(3)}` : n;
}

/** A machine's system as a person reads it (`Windows`); a system this build has no words for is shown as reported. */
export function systemName(os: string | undefined): string {
  if (!os) return '';
  const key = `os-${os}`;
  const text = t(key);
  return text === key ? os : text;
}

/**
 * The card's title: one fixed sentence. The name and the system come from the machine or browser that asks, so they are NOT built into a
 * sentence with the address (a name such as `x" (linux, 10.0.0.1) wants to join. New machine "y` would pass for the address): each
 * has its own labelled row on the card, and only the address is the hub's own observation.
 */
export function pairTitle(r: PairRequestModel): string {
  return t(r.kind === 'browser' ? 'pair-browser-title' : 'pair-machine-title');
}

/** Text a machine or browser sent about itself, made safe to show: no control character, no character that reorders text or hides. */
export function peerText(s: string): string {
  return replaceHidden(s).replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').replace(/\s+/g, ' ').trim();
}

/**
 * `peerText`, set between Unicode isolates: for a name placed INSIDE a sentence. The messages are formatted without Fluent's own
 * isolation (`useIsolating: false`), so without this a name that runs the other way could reorder the words around it.
 */
export const isolated = (s: string): string => `\u2068${peerText(s)}\u2069`;

/** How long after the question appears before "Yes, the numbers match" works: a double-click on Approve must not reach it. */
export const MIN_THINK_MS = 500;

/** t-18853: the request was already answered (`pair-before-*`): allowed, allowed though the owner says no now, denied, run out with nobody let in, or over. */
export type PairBefore = 'before-allowed' | 'before-allowed-machine' | 'before-allowed-browser' | 'before-denied' | 'before-expired' | 'before-over';
const isBefore = (a: string): a is PairBefore => a.startsWith('before-');

/** What the owner has done on one request's card. Approving takes two presses (`approve`, then `send` once `armed`), so a reflex click lets nobody in. */
export interface PairCardState { step: 'idle' | 'confirm' | 'busy' | 'sent'; failed: boolean; /** the hub refused to trust the device (the sign-in itself can still be allowed) */ trustFailed: boolean; /** nobody knows whether the answer arrived (t-18853) */ unsure?: boolean | undefined; before?: PairBefore | undefined; replace: boolean; /** the question has been up long enough to answer */ armed: boolean }
export type PairCardAction =
  | { type: 'approve' } // the first press of Approve: asks "do the numbers match?"
  | { type: 'armed' } // MIN_THINK_MS after the question appeared
  | { type: 'back' }
  | { type: 'send'; approve: boolean } // an answer goes out: a yes only from the question, once armed; a deny from the card
  | { type: 'answered'; answer: 'ok' | 'taken' | 'failed' | 'trust-failed' | 'unanswered' | PairBefore }
  | { type: 'replace'; on: boolean };
export const initialPairCard: PairCardState = { step: 'idle', failed: false, trustFailed: false, replace: false, armed: false };

/**
 * The card's steps. `taken` (the hub kept the request open and said the name belongs to an enrolled machine) brings the card back to its
 * start: the owner chooses about Replace, then goes through the two presses again. Choosing Replace also starts the two presses over, so
 * the confirmation always follows the last choice. A `send` that is not allowed returns the same state object.
 */
export function pairCardReducer(s: PairCardState, a: PairCardAction): PairCardState {
  switch (a.type) {
    case 'approve': return s.step === 'idle' ? { ...s, step: 'confirm', failed: false, trustFailed: false, unsure: undefined, before: undefined, armed: false } : s;
    case 'armed': return s.step === 'confirm' ? { ...s, armed: true } : s;
    case 'back': return s.step === 'confirm' ? { ...s, step: 'idle', armed: false } : s;
    case 'send':
      if (a.approve) return s.step === 'confirm' && s.armed ? { ...s, step: 'busy', failed: false, trustFailed: false, unsure: undefined, before: undefined } : s;
      return s.step === 'idle' ? { ...s, step: 'busy', failed: false, trustFailed: false, unsure: undefined, before: undefined } : s;
    case 'answered': return s.step !== 'busy' ? s : { ...s, step: a.answer === 'ok' ? 'sent' : 'idle', failed: a.answer === 'failed' || a.answer === 'trust-failed', trustFailed: a.answer === 'trust-failed', unsure: a.answer === 'unanswered' || undefined, before: isBefore(a.answer) ? a.answer : undefined, armed: false };
    case 'replace': return s.step === 'busy' || s.step === 'sent' ? s : { ...s, replace: a.on, step: 'idle', armed: false };
  }
}
