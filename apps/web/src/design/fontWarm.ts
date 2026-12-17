// The shipped UI font's Latin Extended face (app.css @font-face, ADR-0024 Amendment B) is fetched only once a letter in its range is
// laid out, so a Turkish window drew ğ ş ı İ in the system font for a moment (S7, WebKit and Chromium). A language that writes those
// letters asks for the face as soon as it is chosen, alongside its messages' chunk; English never fetches it.
const EXTENDED_LATIN = new Set(['tr']);

/** Starts the fetch of the Latin Extended face when `lang` writes letters from it. Never throws, never waits. */
export function warmFontFor(lang: string, fonts: Pick<FontFaceSet, 'load'> | undefined = typeof document !== 'undefined' ? document.fonts : undefined): boolean {
  if (!fonts || !EXTENDED_LATIN.has(lang.split(/[-_]/)[0]?.toLowerCase() ?? '')) return false;
  try {
    void fonts.load('1em "Inter Variable"', 'ğşİ').catch(() => {});
  } catch { /* A browser without the font loading API draws the letters when they come, as before. */ }
  return true;
}
