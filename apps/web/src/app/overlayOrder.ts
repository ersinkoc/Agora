// Floating requests share the attention layer's one dialog slot (macOS real-machine run 2026-12-03, F2).
// Home and My machines already show every request in place.
export function floatingPairsOf<T>(cards: readonly T[] | undefined, showsHome: boolean, onMachinesPage: boolean): readonly T[] {
  return !showsHome && !onMachinesPage ? cards ?? [] : [];
}
