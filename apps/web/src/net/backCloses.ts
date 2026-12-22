import { useEffect, useRef } from 'react';

/** The history entry an open sheet stands on, so the phone's Back closes the sheet and stays on the page (t-11990). */
const SHEET_STATE = 'agoraSheet';

let openSheets = 0;
let following = false;
/** Each entry the window stands on gets a number in its state, larger for a newer entry, so a popstate onto a sheet's entry knows
 *  whether it came from a newer entry (Back) or an older one (Forward). Started at the clock, so an entry made after a reload is newer
 *  than every entry made before it. */
const SEQ = 'agoraSeq';
/** A sheet entry a page was opened over: Forward onto it goes on to that page. Also kept in memory for a jump that skips the entry. */
const ABOVE = 'agoraSheetAbove';
let seq = Date.now();
let here = 0;
let hereSheet = false;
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
    }
    here = seqOf() ?? 0;
    hereSheet = onSheetEntry();
    if (now === undefined || openSheets > 0 || !hereSheet) return;
    if (from > here) {
      if (!state()[ABOVE]) mark({ [ABOVE]: true });
      history.back();
    } else if (state()[ABOVE] || above.has(here)) history.forward();
    else history.back();
  };
  window.addEventListener('popstate', moved);
  window.addEventListener('hashchange', moved);
}

/** While the caller is drawn, the phone's Back closes it (`onClose`) and stays on the page: an agent card's sheet (t-11990), and what fills
 *  the whole screen over an agent, its files and its changes (F518532). */
export function useBackCloses(onClose: () => void): void {
  const close = useRef(onClose);
  close.current = onClose;
  // Back: opening pushes one entry on the same address; Back pops it and closes the sheet. Any other close takes the entry back off, so
  // the next Back leaves the page as before. Counted, not per instance, so StrictMode's second mount neither pushes twice nor goes back.
  useEffect(() => {
    follow();
    openSheets += 1;
    if (!onSheetEntry()) {
      const { [ABOVE]: _, ...below } = state();
      history.pushState({ ...below, [SHEET_STATE]: true, [SEQ]: ++seq }, '');
      here = seq;
      hereSheet = true;
    }
    const back = () => { if (!onSheetEntry()) close.current(); };
    window.addEventListener('popstate', back);
    return () => {
      window.removeEventListener('popstate', back);
      openSheets -= 1;
      setTimeout(() => { if (openSheets === 0 && onSheetEntry()) history.back(); }, 0);
    };
  }, []);
}

/** The same for a dialog other screens draw too, where the phone alone wants it: drawn beside it. */
export function BackCloses({ onClose }: { onClose: () => void }) {
  useBackCloses(onClose);
  return null;
}
