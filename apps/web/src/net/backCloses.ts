import { useEffect } from 'react';

/** The history entry an open sheet stands on, so the phone's Back closes the sheet and stays on the page (t-11990). */
const SHEET_STATE = 'agoraSheet';

let openSheets = 0;
let following = false;
/** The window is on its way to another address: a step back now would call that off, and the person would stay where they were. */
let leaving = false;

/** Loads another address in this window. An action of a menu or dialog that does this closes it too, and closing takes its history entry
 *  off a moment later (`stand`); a browser drops a load that has begun when such a step comes. Not told by `beforeunload`, which an
 *  iPhone does not send. */
export function loadAddress(href: string, w: Window = window): void {
  pendingStep = undefined;
  leaving = true;
  w.location.assign(href);
}

/** Each entry the window stands on gets a number in its state, larger for a newer entry, so a popstate onto a sheet's entry knows
 *  whether it came from a newer entry (Back) or an older one (Forward). Started at the clock, so an entry made after a reload is newer
 *  than every entry made before it. */
const SEQ = 'agoraSeq';
/** A sheet entry a page was opened over: Forward onto it goes on to that page. Also kept in memory for a jump that skips the entry. */
const ABOVE = 'agoraSheetAbove';
let seq = Date.now();
let here = 0;
let hereSheet = false;
// A close requested Back, but the browser has yet to reach the page beneath the sheet (t-13876).
let underSheet = 0;
let pendingStep: { sheet: number; page: number; hash?: string } | undefined;
const above = new Set<number>();
const state = () => (history.state as Record<string, unknown> | null) ?? {};
const onSheetEntry = () => !!state()[SHEET_STATE];
const seqOf = () => { const n = state()[SEQ]; return typeof n === 'number' ? n : undefined; };
const mark = (extra: Record<string, unknown> = {}) => history.replaceState({ ...state(), ...extra }, '');

/** A page an action of the sheet opened stands on a newer entry than the closed sheet's (which cannot be taken out from under it). Back
 *  from that page lands on the sheet's entry with no sheet open: it is stepped over, so one Back is one step the person sees. Forward
 *  from the page under it lands there too: it goes on to the page that was opened over it, or, if none was, back where it came from
 *  (t-12015, agent-272's note 2 on t-11990). */
function follow() {
  if (following) return;
  following = true;
  if (seqOf() === undefined) mark({ [SEQ]: ++seq });
  here = seqOf() ?? 0;
  hereSheet = onSheetEntry();
  const moved = () => {
    const now = seqOf();
    if (now !== undefined && now === here) return; // the hashchange after a popstate already handled
    const from = here;
    const fromSheet = hereSheet;
    if (now === undefined) {
      // A new entry: a page opened from here. Remembered when here was a sheet's entry, for a Forward onto it later.
      mark({ [SEQ]: ++seq });
      if (fromSheet) above.add(from);
      if (pendingStep) pendingStep.hash = location.hash;
    }
    here = seqOf() ?? 0;
    hereSheet = onSheetEntry();
    if (pendingStep && now !== undefined) {
      const { sheet, page, hash } = pendingStep;
      pendingStep = undefined;
      // This step belonged to the previous sheet. Give its replacement a fresh entry, without sending it Escape.
      if (now === page && openSheets > 0) { stand(); return; }
      // A second tap opened a page before our step arrived. Keep that page, with one Back to the page underneath.
      if (hash !== undefined && (now === sheet || now === page) && !leaving) {
        if (now === sheet) history.forward();
        else location.hash = hash;
        return;
      }
    }
    if (openSheets > 0) {
      // Back from the entry of what is open closes the top of it. Whatever is still open then (a dialog under it, one that asks first or
      // is busy) stands on an entry of its own again, so the next Back does not leave the page under it either.
      if (now !== undefined && fromSheet && !hereSheet && from > here) closeTop();
      setTimeout(stand, 0);
      return;
    }
    if (now === undefined || !hereSheet) return;
    if (from > here) {
      if (!state()[ABOVE]) mark({ [ABOVE]: true });
      history.back();
    } else if (state()[ABOVE] || above.has(here)) history.forward();
    else history.back();
  };
  window.addEventListener('popstate', moved);
  window.addEventListener('hashchange', moved);
}

/** Everything open over the page that a press elsewhere or Escape would close, the top of it last: the window's dialogs, sheets, menus and
 *  popovers are all drawn beside the page (`#root`), each in a child of the body. What stands in the page (a request card, a notice, a
 *  question in the message box) is part of it. */
const OPEN = ['dialog', 'alertdialog', 'menu', 'listbox'].map((role) => `[role=${role}]:not([data-state=closed])`).join(',');
const opened = () => [...document.body.children].flatMap((e) => (e.id === 'root' ? [] : e.matches(OPEN) ? [e] : [...e.querySelectorAll(OPEN)].slice(0, 1)));

/** As Escape does, so each keeps its own rules: an open list closes before its dialog, and a dialog that is busy stays. */
function closeTop(): void {
  const top = opened().at(-1);
  const focused = document.activeElement;
  (top?.contains(focused) ? focused : top)?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
}

/** Puts what is open on a history entry of its own, on the same address, or takes that entry off once nothing is open. */
function stand(): void {
  if (leaving) return;
  if (openSheets > 0 && !onSheetEntry()) {
    // The page's own entry may have come without an event (replaceState, pushState), so without a number: Back onto it would look new.
    if (seqOf() === undefined) mark({ [SEQ]: ++seq });
    underSheet = seqOf() ?? 0;
    const { [ABOVE]: _, ...below } = state();
    history.pushState({ ...below, [SHEET_STATE]: true, [SEQ]: ++seq }, '');
    here = seq;
    hereSheet = true;
  } else if (openSheets === 0 && onSheetEntry() && !pendingStep) {
    const step = { sheet: here, page: underSheet };
    pendingStep = step;
    // A cancelled navigation may drop the step entirely. Never treat a later Back as ours indefinitely.
    setTimeout(() => { if (pendingStep === step) pendingStep = undefined; }, 1000);
    history.back();
  }
}

/** On a phone (`on`), Back closes what is open over the page and stays on the page (t-11990 for an agent's sheet; F518532 and F518534 for
 *  everything else, which stayed open while the page under it changed). Drawn once, by the window. */
export function useBackCloses(on: boolean): void {
  useEffect(() => {
    if (!on) return;
    follow();
    const look = () => {
      const was = openSheets;
      openSheets = opened().length;
      if (was === 0 && openSheets > 0) {
        leaving = false; // opened by the person, so the window is still here
        stand();
      }
      // A moment later: one that another replaces keeps the entry, and one whose action opened a page is under that page's entry.
      else if (was > 0 && openSheets === 0) {
        pendingStep = undefined; // A new dismissal can try again even if the previous step never arrived.
        setTimeout(stand, 0);
      }
    };
    look();
    // Only the body's own children come and go here (never what a terminal draws); one that closes with an animation says so first.
    const watch = new MutationObserver(look);
    watch.observe(document.body, { childList: true });
    const closing = new MutationObserver(look);
    closing.observe(document.body, { subtree: true, attributeFilter: ['data-state'] });
    return () => {
      watch.disconnect();
      closing.disconnect();
      openSheets = 0;
      setTimeout(stand, 0);
    };
  }, [on]);
}
