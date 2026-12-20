import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, type PointerEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';

/** The history entry an open sheet stands on, so the phone's Back closes the sheet and stays on the page (t-11990). */
const SHEET_STATE = 'agoraSheet';
/** How far down a drag from the grab or the head has to go to close the sheet; a shorter one springs back. */
export const SHEET_SWIPE_CLOSE = 64;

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

/** The phone's More for an agent card: the card's back (its actions) in a bottom sheet over the list (docs/ux/agent-cards.md section 3).
 *  The list's rows are short on a phone and take no turning card, so the same actions open as a sheet. A tap outside, Escape, a swipe down
 *  from its grab or head, or the phone's Back closes it, and focus returns to the row's More button (the caller). */
export function AgentSheet({ agent, onClose, children }: { agent: AgentTileModel; onClose: () => void; children: ReactNode }) {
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
  // A swipe down from the grab or the head: the sheet follows the finger and closes past SHEET_SWIPE_CLOSE, else springs back.
  const drag = useRef<{ id: number; y: number; dy: number } | null>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const place = (dy: number, settle = false) => {
    const el = sheet.current;
    if (!el) return;
    el.style.transition = settle ? '' : 'none';
    el.style.transform = dy > 0 ? `translateY(${dy}px)` : '';
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !(e.target as Element).closest('[data-sheet-drag]')) return;
    drag.current = { id: e.pointerId, y: e.clientY, dy: 0 };
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    d.dy = Math.max(0, e.clientY - d.y);
    // Held once it moves, so the finger may leave the grab; a tap on the head's close button stays a tap.
    if (d.dy > 4 && e.currentTarget.hasPointerCapture?.(e.pointerId) === false) e.currentTarget.setPointerCapture?.(e.pointerId);
    place(d.dy);
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    if (e.type === 'pointerup' && d.dy >= SHEET_SWIPE_CLOSE) { close.current(); return; }
    place(0, true);
  };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="menu-scrim" />
        <Dialog.Content ref={sheet} className="menu-sheet phone-sheet" aria-describedby={undefined} data-agent-sheet={agent.id}
          onCloseAutoFocus={(e) => { e.preventDefault(); }} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
          <div className="menu-sheet__grab" data-sheet-drag aria-hidden />
          <Dialog.Title className="sr-only">{t('agent-more-for', { name: visible(agent.name) })}</Dialog.Title>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
