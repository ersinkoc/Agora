// The window's mark (ADR-0024 Amendment D, decision 6): a drawn wing-A on the brand gradient. It holds no product word, so the staged
// rename (ADR-0188) never touches it; the name beside it, or the control's accessible name, says what it is. One drawing for the top
// bar, the phone, the hub strip, sign-in, the favicon and the app icons (public/icon.svg draws the same two strokes). It imports
// nothing, so the sign-in entry can take it by file. Decoration only: aria-hidden; a button around it carries the name.
// `size`: s 24 px (the top bar), m 28 px (the phone), l 32 px (the hub strip), xl 40 px (sign-in).
export const MARK_PATHS = ['M4 20 12 4l8 16', 'M6.8 14.6c3.6-2.6 8.2-2.8 11.6-.6'] as const;

export function BrandMark({ size = 's' }: { size?: 's' | 'm' | 'l' | 'xl' }) {
  return (
    <span aria-hidden className={`kit-brandmark kit-brandmark--${size}`}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round">
        {MARK_PATHS.map((d) => <path key={d} d={d} />)}
      </svg>
    </span>
  );
}
