import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';

// What the line and one line of text above it take, in letters of the text.
const ROOM_EM = 3.5;
const STEPS = Array.from({ length: 101 }, (_, i) => i / 100);

/** The last thing in a text that may scroll above its answers (t-18886): while the end of the text has not been in sight, a line at the lower
 *  edge says that there is more. It lies over the edge and takes no room, so nothing moves when it comes or goes; a screen reader, which
 *  meets the whole text anyway, is not told. It is for a request in a window of its own: on a page the page itself scrolls. And it comes
 *  only where at least a line of the text stands above it, so it never lies over the title (T18886-TITLE).
 *  `from`: the id of what the text begins with, where a title scrolls with it: what stands above is not counted as text. */
export function MoreBelow({ from }: { from?: string }) {
  const end = useRef<HTMLSpanElement>(null);
  const [more, setMore] = useState(false);
  useEffect(() => {
    const text = end.current?.parentElement;
    if (!end.current || !text?.closest('[role="dialog"], [role="alertdialog"]') || typeof IntersectionObserver !== 'function') return;
    const last = end.current;
    let below = false, wasBelow = false, room = true, high = 0, need = 0, watch: IntersectionObserver | undefined, sizes: ResizeObserver | undefined;
    const stop = () => { watch?.disconnect(); sizes?.disconnect(); };
    const hear = (entries: IntersectionObserverEntry[]) => {
      let read = false;
      for (const entry of entries) { // the newest word on each comes last
        if (entry.target === text) room = entry.intersectionRect.height >= need - 1;
        else { below = !entry.isIntersecting; read = !below; }
      }
      setMore(below && room);
      // Read to its end: once is enough. A text that has fitted so far may still outgrow its room (a late font, a lower window).
      if (read && wasBelow) stop();
      wasBelow ||= below;
    };
    const look = () => {
      watch?.disconnect();
      const first = (from && document.getElementById(from)) || text;
      const lead = first === text ? 0 : first.getBoundingClientRect().top - text.getBoundingClientRect().top + text.scrollTop;
      need = lead + ROOM_EM * (parseFloat(getComputedStyle(first).fontSize) || 16);
      high = text.getBoundingClientRect().height;
      watch = new IntersectionObserver(hear, { threshold: high > need ? [...STEPS, need / high] : STEPS });
      watch.observe(text);
      watch.observe(last);
    };
    look();
    // A lower window or a phone's keyboard makes the text's own box lower. It stays wholly in sight, which the watch above never tells: look anew.
    if (typeof ResizeObserver === 'function') {
      sizes = new ResizeObserver(() => { if (text.getBoundingClientRect().height !== high) look(); });
      sizes.observe(text);
    }
    return stop;
  }, [from]);
  return <><span ref={end} aria-hidden className="more-below__end" />{more && <span aria-hidden data-more-below className="more-below"><span>{t('request-more-below')}</span></span>}</>;
}
