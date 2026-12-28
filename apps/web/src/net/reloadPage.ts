// t-15604: Reload, after a part of the window did not come. An older WebKit (Playwright's build 2370; 2388 no longer) keeps the failed load
// of a module for the tab, also past `location.reload()`: it draws the page from its own memory, asks for nothing, and the part fails
// again until a new tab. So the press asks for the page's files once, past every cache, and reloads then: one press, one try. A file that
// is gone for good (the hub was updated) answers at once; a network that does not answer holds the press for `LIMIT_MS` at most.
export const LIMIT_MS = 3000;

/** The files the page has asked for by its links and scripts: a part's own, beside the files it needs, is a link Vite adds before it. */
export function pageFiles(page: Document = document): string[] {
  const at = page.location.origin;
  const named = [...page.querySelectorAll<HTMLLinkElement | HTMLScriptElement>('link[rel="modulepreload"], link[rel="stylesheet"], script[src]')]
    .map((x) => ('href' in x ? x.href : x.src));
  return [...new Set(named)].filter((x) => x.startsWith(`${at}/assets/`));
}

/** Asks for the files anew, then runs `then` (at once where there is nothing to ask for). Never fails: a file that does not come says so on
 *  the page that follows. */
export function askAnew(then: () => void, files: readonly string[] = pageFiles()): void {
  if (files.length === 0) { then(); return; }
  let limit: ReturnType<typeof setTimeout> | undefined;
  const all = Promise.allSettled(files.map(async (x) => { await (await fetch(x, { cache: 'reload' })).arrayBuffer(); }));
  void Promise.race([all, new Promise((late) => { limit = setTimeout(late, LIMIT_MS); })]).then(() => { clearTimeout(limit); then(); });
}
