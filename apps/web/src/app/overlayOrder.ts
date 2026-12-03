// One dialog at a time when a machine asks to join (real-machine run 2026-12-03, macOS F2: the floating join card, the "needs you" card
// over it and the "Confirm your Agora's address" card opened together, and the join card took no click until the one over it went).
// Pure: App.tsx draws what these say.

/** The request to join that floats over the window: the first one, away from Home and My machines (they show every request in place). */
export function floatingPairOf<T>(cards: readonly T[] | undefined, showsHome: boolean, onMachinesPage: boolean): T | undefined {
  return !showsHome && !onMachinesPage ? cards?.[0] : undefined;
}

/** The key of the "needs you" item the floating card already shows in full, so the attention layer opens no card for it. */
export const shownInFullKey = (floating: { id: string } | undefined): string | undefined => (floating ? `pair:${floating.id}` : undefined);

/** The address card waits only while a request is on screen as a dialog: a request to join floating over the window, or the "needs
 *  you" card (or its Review) open. A request put off with Later, or one that only waits in a list, does not hold it back, so a forgotten
 *  request cannot keep it away for good. */
export const addressCardWaits = (floating: boolean, attentionCardOpen: boolean): boolean => floating || attentionCardOpen;
