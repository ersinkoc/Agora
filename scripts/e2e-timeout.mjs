// A click that times out in a browser script says what the page was doing, not only that it waited (t-14235). In CI a click once got no
// answer for 12 s inside the browser's own "scrolling into view" step, and its log could not tell a page that was busy from a browser that
// drew no frame. Nothing runs in the page before a timeout, so a script measures and sees what it did before.
import { mkdtempSync } from 'node:fs';
import { cpus, loadavg, tmpdir } from 'node:os';
import { join } from 'node:path';
import { within } from './e2e-network.mjs';

const ACTIONS = ['click', 'dblclick', 'tap', 'hover', 'fill', 'press', 'check', 'uncheck', 'selectOption', 'dragTo', 'scrollIntoViewIfNeeded'];
// A script that gives an action less than this expects that it may not come, and catches it.
const EXPECTED = 5000;
const LATE = Symbol('late');
// What `work` gives, LATE after `ms`, or the first line of its error.
const ask = (work, ms) => within(work.catch((e) => new Error(e.message.split('\n')[0])), ms, () => LATE);

/** What `page` does now, in one line: whether it answers, whether it draws, the machine's load. Takes at most 8 s, never throws. */
export async function pageNow(page) {
  if (page.isClosed()) return 'the page is closed';
  const asked = Date.now();
  const answer = await ask(page.evaluate(() => document.visibilityState), 3000);
  const load = `load ${loadavg()[0].toFixed(1)} on ${cpus().length} processors`;
  if (answer === LATE) return `the page or its browser does not answer (3 s); ${load}`;
  if (answer instanceof Error) return `the page cannot be asked (${answer.message}); ${load}`;
  const said = `the page answers (${Date.now() - asked} ms, ${answer})`;
  const frame = await ask(page.evaluate(() => new Promise((resolve) => {
    const start = performance.now();
    requestAnimationFrame(() => resolve(Math.round(performance.now() - start)));
  })), 2000);
  const drew = frame === LATE ? 'but draws no frame (2 s)' : frame instanceof Error ? `and could not be asked for a frame (${frame.message})` : `and draws (a frame after ${frame} ms)`;
  let picture = 'no picture';
  try {
    const path = join(mkdtempSync(join(tmpdir(), 'agora-e2e-timeout-')), 'page.png');
    if (Buffer.isBuffer(await ask(page.screenshot({ path, timeout: 3000 }), 3000))) picture = `picture ${path}`;
  } catch { /* said as no picture */ }
  return `${said} ${drew}; ${load}; ${picture}`;
}

let told = false;
/** From now on, an action of any locator that runs into its time limit prints `pageNow` before its error goes on unchanged. */
export function tellTimeouts(page) {
  if (told) return;
  told = true;
  const locator = Object.getPrototypeOf(page.locator('body'));
  for (const name of ACTIONS) {
    const action = locator[name];
    if (typeof action !== 'function') continue;
    locator[name] = async function (...args) {
      const started = Date.now();
      try {
        return await action.apply(this, args);
      } catch (e) {
        const waited = Date.now() - started;
        if (e?.name === 'TimeoutError' && waited >= EXPECTED) console.log(`${name} timed out after ${waited} ms: ${await pageNow(this.page())}`);
        throw e;
      }
    };
  }
}
