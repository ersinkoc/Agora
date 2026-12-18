/**
 * Calls `measure` again once the window's fonts finish loading, a frame later, and returns the way to stop. A part that decides what
 * to show from measured text widths (a tab strip's give-way, an Agents-list head's counts) is measured when drawn and when its box
 * resizes; a font that arrives late (the window's own Inter after a fallback of another width) changes what the words need but not
 * the box, so no resize fires and the part keeps what it chose in the fallback. The frame is for WebKit, which tells of the load
 * before its layout uses the new font.
 */
export function onFontsLoaded(measure: () => void): () => void {
  const fonts = typeof document !== 'undefined' ? document.fonts : undefined;
  if (!fonts) return () => {};
  let frame = 0;
  let live = true;
  const later = () => { if (frame) cancelAnimationFrame(frame); frame = requestAnimationFrame(() => { if (live) measure(); }); };
  fonts.addEventListener?.('loadingdone', later);
  void fonts.ready?.then(later);
  return () => { live = false; if (frame) cancelAnimationFrame(frame); fonts.removeEventListener?.('loadingdone', later); };
}
