// Opening the window when one of its files does not come (t-19524). The entry used to say "Agora was updated" for any failure, also when
// the network was gone for a moment on a hub that had not changed. A failed load is no proof of another build, so the hub is asked first.
import { languageReady } from './i18n';
import { type PartFiles, verifyPartFiles } from './net/partFiles';
import { LIMIT_MS } from './net/reloadPage';

/** `updated`: another build is on the hub. `away`: the hub does not answer; it is tried again by itself. `lost`: the hub answers with this
 *  build and the window did not come twice, so only a reload helps (WebKit keeps a failed load for the tab). */
export type WindowState = 'updated' | 'away' | 'lost';

/** The waits between two tries while the hub does not answer; the last one stays. */
export const AWAY_WAITS = [3000, 6000, 12000, 30000] as const;

/** Loads the window until it is there, then draws it. `missing` draws what stands in its place meanwhile, with a try by hand. */
export function openWindow<W>(load: () => Promise<W>, draw: (window: W) => void, missing: (state: WindowState, again: () => void) => void,
  words: () => Promise<void> = languageReady, verify: () => Promise<PartFiles> = verifyPartFiles): void {
  let trying = false, missedBack = false, waits = 0, timer: ReturnType<typeof setTimeout> | undefined;
  // A page nobody sees asks nothing; seen again, or with the network back, it asks at once: after the try under way, if there is one, which
  // may have begun without the network. That try cannot be given up: on a network that swallows what is sent, it lasts as long as the
  // browser lets a file's request last, and neither this nor a press ends it.
  const back = () => { if (document.hidden) return; if (trying) missedBack = true; else start(); };
  const listen = (on: boolean) => {
    const change = on ? 'addEventListener' : 'removeEventListener';
    document[change]('visibilitychange', back);
    window[change]('online', back);
  };
  const attempt = async (second: boolean): Promise<void> => {
    let loaded: { window: W } | undefined;
    try { loaded = { window: await load() }; } catch (error) { console.error('could not load the window', error); }
    // Outside the catch: an error while drawing is not a missing file.
    if (loaded) { listen(false); draw(loaded.window); return; }
    const build = await verify();
    if (build === 'same' && !second) return attempt(true);
    // In the person's language, where its words come; words that stay away hold this up for `LIMIT_MS` at most.
    await Promise.race([words(), new Promise((late) => { setTimeout(late, LIMIT_MS); })]);
    trying = false;
    missing(build === 'updated' ? 'updated' : build === 'same' ? 'lost' : 'away', start);
    if (build !== 'unreachable') { listen(false); return; }
    if (missedBack) { start(); return; }
    timer = setTimeout(back, AWAY_WAITS[Math.min(waits++, AWAY_WAITS.length - 1)]);
  };
  const start = () => {
    if (trying) return;
    trying = true;
    missedBack = false;
    clearTimeout(timer);
    listen(true);
    void attempt(false);
  };
  start();
}
