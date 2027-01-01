import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';

/** The last thing in a text that may scroll above its answers (t-18886): while the end of the text has not been in sight, a line at the lower
 *  edge says that there is more. It lies over the edge and takes no room, so nothing moves when it comes or goes; a screen reader, which
 *  meets the whole text anyway, is not told. */
export function MoreBelow() {
  const end = useRef<HTMLSpanElement>(null);
  const [more, setMore] = useState(false);
  useEffect(() => {
    if (!end.current || typeof IntersectionObserver !== 'function') return;
    let wasBelow = false;
    const watch = new IntersectionObserver((entries) => {
      const seen = entries[entries.length - 1]!.isIntersecting; // the newest word on it
      setMore(!seen);
      // Read to its end: once is enough. A text that has fitted so far may still outgrow its room (a late font, a lower window).
      if (seen && wasBelow) watch.disconnect();
      wasBelow ||= !seen;
    });
    watch.observe(end.current);
    return () => watch.disconnect();
  }, []);
  return <><span ref={end} aria-hidden className="more-below__end" />{more && <span aria-hidden data-more-below className="more-below"><span>{t('request-more-below')}</span></span>}</>;
}
