// t-12441, t-12803: tells a dead Chromium network process from a broken page. Chromium does its networking in a process of its own. When
// that dies (CI 50888369259), every request under way ends in ERR_ABORTED at once, the window's code does not load, and a wait ends as
// if the page were broken. Its id, as Chromium says it, tells the two apart: only when it changed while a step or the one just
// before it ran is the step done again, and only `max` times in a run; any other failure stands the first time. The step before counts
// because it may pass on what it had loaded already, and Vite's client, its socket gone, reloads the page a moment later. WebKit says no such id, so there nothing is ever done again.

// `work`, or what `late` gives (or throws) once `ms` have passed.
export const within = async (work, ms, late) => {
  let timer;
  try {
    return await Promise.race([work, new Promise((done, fail) => { timer = setTimeout(() => { try { done(late()); } catch (e) { fail(e); } }, ms); })]);
  } finally {
    clearTimeout(timer);
  }
};

// t-13114: a page that answers nothing at all, not even `1`, while the process lives (CI runs 50942254515, 50985755283). It says nothing
// of what the page shows, so a step may name its page and server (`silent`) and is then done again once in a run, on a new page. A page
// that answers is judged by what it shows, the first time; so is one whose server is silent too.
export const pageSilent = async (page, url, ms = 5000) => {
  const answers = await within(page.evaluate(() => 1).then(() => true, () => true), ms, () => false);
  return !answers && within(fetch(url).then((a) => a.ok, () => false), ms, () => false);
};

export function watchNetwork(browser, { max = 5 } = {}) {
  const session = browser.browserType().name() === 'chromium' ? browser.newBrowserCDPSession() : undefined;
  session?.catch(() => {});
  let crashes = 0;
  let silences = 0;
  // The id a failure is held against (the step before's, at its start), and the one the latest step started with.
  let known;
  let latest;
  let marked;
  // The process's id, undefined while there is none, or 'unknown' when the browser itself does not answer: that is no sign of a crash,
  // so nothing runs again for it.
  const id = async () => {
    if (!session) return 'unknown';
    return within(session.then((s) => s.send('SystemInfo.getProcessInfo')).then((i) => i.processInfo.find((p) => p.type === 'network.mojom.NetworkService')?.id), 5000, () => 'unknown')
      .catch(() => 'unknown');
  };
  // Chromium starts a new one when it is next needed, so having had none and now having one is no death.
  const other = (then, now) => ![now, then].includes('unknown') && then !== undefined && now !== then;
  const died = (then, now) => `Chromium's network process died (${then}, now ${now ?? 'none'})`;
  const net = {
    // For a message only: `said` answers that the process died since `mark`, or nothing.
    mark: async () => { marked = await id(); },
    said: async () => { const now = await id(); return other(marked, now) ? died(marked, now) : ''; },
    // Runs `run`. When it fails and the network process died in it or in the step before, `again` gets the page ready (it may open a
    // new one) and it runs once more, so `run` must set the state it needs itself. Any other failure goes to `failed` with the ids, and
    // is thrown. With `silent`, a step whose page answers nothing is done again too, once in a run ([`pageSilent`]): `failed` then gets
    // `true` after the ids, for what the page did before it is given up.
    step: async (what, run, { again, failed, silent } = {}) => {
      const now = await id();
      known = latest ?? now;
      latest = now;
      for (;;) {
        try {
          return await run();
        } catch (e) {
          const now = await id();
          if (other(known, now) && ++crashes <= max) {
            console.log(`note: ${what}: ${died(known, now)}, crash ${crashes}; the step runs again (${String(e.message).split('\n')[0]})`);
            known = latest = await id();
            await again?.();
            continue;
          }
          if (silences === 0 && await silent?.()) {
            silences++;
            console.log(`note: ${what}: the page answers nothing, though the server and the network process ${now ?? 'none'} do; opened anew, once in a run (${String(e.message).split('\n')[0]})`);
            await failed?.(`network process ${known}, now ${now ?? 'none'}`, true);
            known = latest = await id();
            await again?.();
            continue;
          }
          await failed?.(`network process ${known}, now ${now ?? 'none'}`);
          throw e;
        }
      }
    },
    // A step that opens its own contexts and leaves nothing for the next one: done again, what it left open is closed first. A script that
    // counts failures and goes on gives `count` and `reset`: a part that counted some while the process died is done again too, and what
    // the cut run counted goes with it. Without a death they stand.
    part: (what, run, { count = () => 0, reset = () => {} } = {}) => {
      const before = count();
      return net.step(what, async () => {
        await run();
        if (count() > before && other(known, await id())) throw new Error(`${count() - before} failed`);
      }, { again: async () => {
        await Promise.all(browser.contexts().map((c) => c.close().catch(() => {})));
        reset(before);
      } });
    },
  };
  return net;
}

// Says at the browser's close that its network process died since now, whatever became of the run: it repeats nothing and changes no
// result. For the helpers that start a browser (e2e-engine.mjs, browser-harness.mjs), so every script of theirs names it.
export async function nameNetworkDeath(browser) {
  const net = watchNetwork(browser);
  await net.mark();
  const close = browser.close.bind(browser);
  browser.close = async (...args) => {
    const died = await net.said();
    if (died) console.log(`note: ${died} during this run; a failure after it may be its doing, not the page's`);
    return close(...args);
  };
  return browser;
}
