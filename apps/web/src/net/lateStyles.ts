// t-19508: a late part of the window (the Office, a terminal, a project's pages) brings a stylesheet of its own. Vite's preload helper asks
// for it once: when the browser refuses it, the helper sees its `<link>` standing in the page and never asks again, so one lost request
// left the part without its styles for the rest of the visit. The link is asked for again here, in its own place, so the order of the
// styles stays. Another build on the hub no longer has the file: then nothing is asked, and the window's notice with Reload is the answer.
import { verifyPartFiles } from './partFiles';

/** The waits before the next tries, in ms. After the last one a stylesheet rests until the connection returns (`askStylesAgain`). */
export const STYLE_WAITS = [300, 600, 1200] as const;

interface Lost { tries: number; asking: boolean; timer?: ReturnType<typeof setTimeout> }
const lost = new Map<string, Lost>();

const linkOf = (href: string) => [...document.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"]')].find((link) => link.href === href);

function ask(href: string, entry: Lost): void {
  entry.asking = true;
  void verifyPartFiles().then((build) => {
    if (lost.get(href) !== entry) return;
    const old = build === 'updated' ? undefined : linkOf(href);
    if (!old) { lost.delete(href); return; }
    // A link that failed asks for nothing more; only a fresh one does.
    const link = old.cloneNode() as HTMLLinkElement;
    link.addEventListener('load', () => { if (lost.get(href) === entry) lost.delete(href); });
    link.addEventListener('error', () => { entry.asking = false; askLater(href, entry); });
    old.replaceWith(link);
  });
}

function askLater(href: string, entry: Lost): void {
  const wait = STYLE_WAITS[entry.tries];
  if (wait === undefined) return;
  entry.tries += 1;
  entry.timer = setTimeout(() => ask(href, entry), wait);
}

/** A stylesheet did not come. `later`: the page seems to be going away, so nothing is asked at once; one that goes never asks. */
export function styleLost(address: string, later: boolean): void {
  const href = new URL(address, document.baseURI).href;
  if (lost.has(href) || !linkOf(href)) return;
  const entry: Lost = { tries: 0, asking: false };
  lost.set(href, entry);
  if (later) askLater(href, entry); else ask(href, entry);
}

/** The connection is back: what is still missing is asked for once more, at once. */
export function askStylesAgain(): void {
  for (const [href, entry] of lost) {
    if (entry.asking) continue;
    clearTimeout(entry.timer);
    ask(href, entry);
  }
}

/** Forgets what is missing (a window starts). */
export function forgetLostStyles(): void {
  for (const entry of lost.values()) clearTimeout(entry.timer);
  lost.clear();
}
