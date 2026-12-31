// t-17934: Settings › Terminal colours. A light window with an always dark terminal (and the reverse): chosen without a reload, the whole of
// the terminal's surface follows, the window's own parts do not, and a program that asks for the background hears what is drawn.
// Uses the same local build and PW_DIR as e2e-terminal-wheel.mjs. SHOTS=<folder> writes pictures.
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

const shots = process.env.SHOTS;
const stack = await startStack({ viewport: { width: 1280, height: 800 } });
try {
  const { page, start } = stack;
  await start('Shell');
  const host = page.locator('.terminal-host:visible').first();
  const rows = host.locator('.xterm-rows');
  await rows.getByText(/\$\s*$/).first().waitFor();
  const back = page.url();
  // WebKit can cancel a reload while the preceding hash navigation is still in progress.
  const reloadAt = async (hash) => {
    await page.evaluate(async (target) => {
      if (location.hash === target) return;
      const changed = new Promise((resolve) => window.addEventListener('hashchange', () => resolve(), { once: true }));
      location.hash = target;
      await changed;
    }, hash);
    await page.reload();
  };
  const agent = decodeURIComponent(new URL(back).hash.split('/').at(-1));
  const shot = async (name) => { if (shots) await page.screenshot({ path: `${shots}/${name}.png` }); };
  // The brightness (0 to 255) of a computed `rgb(…)`.
  const drawn = () => page.evaluate(() => {
    const light = (css) => { const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); c.fillStyle = css; c.fillRect(0, 0, 1, 1); const [r, g, b] = c.getImageData(0, 0, 1, 1).data; return Math.round((r * 2 + g * 5 + b) / 8); };
    const el = [...document.querySelectorAll('.terminal-host')].find((e) => e.getClientRects().length);
    const css = (e, k) => light(getComputedStyle(e)[k]);
    return { padding: css(el, 'backgroundColor'), screen: css(el.querySelector('.xterm-scrollable-element, .xterm-viewport'), 'backgroundColor'), text: css(el.querySelector('.xterm-rows'), 'color'), window: css(document.body, 'backgroundColor') };
  });
  const terminal = async (dark, window) => {
    const d = await drawn();
    const side = (n) => (n < 128 ? 'dark' : 'light');
    assert.deepEqual({ padding: side(d.padding), text: side(d.text), window: side(d.window) },
      { padding: dark ? 'dark' : 'light', text: dark ? 'light' : 'dark', window }, JSON.stringify(d));
  };
  const scheme = async (mode) => {
    await page.evaluate((m) => { location.hash = '#/settings/look'; localStorage.setItem('agora.theme', m); window.dispatchEvent(new StorageEvent('storage', { key: 'agora.theme' })); }, mode);
    await page.waitForFunction((m) => document.documentElement.dataset.theme === m, mode);
  };
  const choose = async (label) => {
    await page.evaluate(() => { location.hash = '#/settings/terminal'; });
    await page.getByRole('radio', { name: label, exact: true }).click();
  };
  const show = async () => {
    await page.evaluate((u) => { location.hash = new URL(u).hash; }, back);
    await rows.getByText('done-painting', { exact: true }).last().waitFor();
  };
  // The screen only: `clear` on Linux also empties the kept lines, which are read below.
  const wipe = "printf '\\033[H\\033[2J'";
  // The answer to "what is your background" (OSC 11), as the program reads it.
  const asked = async (n) => {
    await host.locator('.xterm-helper-textarea').focus();
    await page.keyboard.type(`${wipe}; stty -echo raw min 0 time 100; printf '\\033]11;?\\007'; a=$(dd bs=64 count=1 2>/dev/null); stty sane; echo "answer-${n} $(printf %s "$a" | tr -d '\\033\\007')"; for i in 1 2 3 4 5 6 7; do printf '\\033[3%sm colour %s \\033[9%sm bright %s \\033[0m plain\\n' $i $i $i $i; done; echo done-painting\n`, { delay: 1 });
    const line = rows.locator(':scope > div').filter({ hasText: new RegExp(`^answer-${n} .*rgb:`) });
    await line.waitFor();
    const [r] = /[0-9a-f]{4}\/[0-9a-f]{4}\/[0-9a-f]{4}/.exec(await line.innerText()) ?? [];
    await rows.getByText('done-painting', { exact: true }).last().waitFor();
    return Number.parseInt((r ?? '').slice(0, 2), 16);
  };

  let n = 0;
  for (const [window, other, otherWord] of [['light', 'dark', 'Always dark'], ['dark', 'light', 'Always light']]) {
    await page.evaluate((u) => { location.hash = new URL(u).hash; }, back);
    await scheme(window);
    await page.evaluate((u) => { location.hash = new URL(u).hash; }, back);
    await host.waitFor();
    const first = await asked(n++);
    assert.equal(first < 128, window === 'dark', `the program heard ${first} in a ${window} window`);
    await terminal(window === 'dark', window);
    await shot(`${window}-as-window`);
    await choose(otherWord);
    if (shots) await page.waitForTimeout(600);
    await shot(`${window}-settings`);
    await show();
    await terminal(other === 'dark', window);
    const heard = await asked(n++);
    assert.equal(heard < 128, other === 'dark', `the program heard ${heard} for an always ${other} terminal`);
    await shot(`${window}-always-${other}`);
    // The marks of a search and the thumb of the scroll bar are the terminal's too.
    await host.locator('.xterm-helper-textarea').focus();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+f' : 'Control+Shift+F');
    const find = page.locator('.terminal-find input');
    await find.fill('colour');
    await shot(`${window}-always-${other}-find`);
    await find.press('Escape');
    // The kept lines are the terminal's, the words and buttons around them the window's: each on its own ground.
    await page.evaluate((agent) => {
      localStorage.setItem('agora.workspace.v1', JSON.stringify({ version: 1, touched: true, focus: 'p0', layout: { version: 1, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [
        { type: 'pane', panel: 'agent', id: 'p0', bind: { agent } }, { type: 'pane', panel: 'conversation', id: 'p1', bind: { agent } }] } } }));
      localStorage.setItem('agora.shell.place', 'agents');
    }, agent);
    await reloadAt('#/');
    const past = page.locator('[data-terminal-history]');
    await past.locator('.terminal-text').getByText('done-painting').first().waitFor();
    const kept = await past.evaluate((e) => {
      const dark = (css) => { const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); c.fillStyle = css; c.fillRect(0, 0, 1, 1); const [r, g, b] = c.getImageData(0, 0, 1, 1).data; return (r * 2 + g * 5 + b) / 8 < 128; };
      const text = e.querySelector('.terminal-text');
      return { frame: dark(getComputedStyle(e.closest('.agent-screen')).backgroundColor), title: dark(getComputedStyle(e.querySelector('h3')).color), lines: dark(getComputedStyle(text).backgroundColor), words: dark(getComputedStyle(text).color) };
    });
    assert.deepEqual(kept, { frame: window === 'dark', title: window !== 'dark', lines: other === 'dark', words: other !== 'dark' });
    await shot(`${window}-always-${other}-history`);
    await reloadAt(new URL(back).hash);
    await host.waitFor();
    await rows.getByText('done-painting', { exact: true }).last().waitFor();
    await terminal(other === 'dark', window);
    await choose('As the window');
    await show();
    await terminal(window === 'dark', window);
    // The time one switch takes to be set and drawn, in the page.
    const ms = await page.evaluate(async () => {
      const at = performance.now();
      const raw = JSON.parse(localStorage.getItem('agora.terminal.prefs'));
      localStorage.setItem('agora.terminal.prefs', JSON.stringify({ ...raw, colours: document.documentElement.dataset.theme === 'light' ? 'dark' : 'light' }));
      window.dispatchEvent(new StorageEvent('storage', { key: 'agora.terminal.prefs' }));
      const set = performance.now() - at;
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      return { set: Math.round(set * 10) / 10, drawn: Math.round(performance.now() - at) };
    });
    console.log(`${window}: a switch took ${ms.set} ms, drawn after ${ms.drawn} ms`);
    await terminal(other === 'dark', window);
    await choose('As the window');
  }
  // A program that asks "dark or light" hears it, and one that asked to be told hears a change; once it ended nothing more is written.
  await page.evaluate((u) => { location.hash = new URL(u).hash; }, back);
  await host.locator('.xterm-helper-textarea').focus();
  const colours = (c) => page.evaluate((colours) => {
    localStorage.setItem('agora.terminal.prefs', JSON.stringify({ ...JSON.parse(localStorage.getItem('agora.terminal.prefs')), colours }));
    window.dispatchEvent(new StorageEvent('storage', { key: 'agora.terminal.prefs' }));
  }, c);
  const row = (text) => rows.locator(':scope > div').filter({ hasText: text });
  for (const mode of ['live', 'reload', 'alternate']) {
    // A previous answer can still be on screen while the shell reads the next command. Wait for this run's answer.
    const askedNow = row(new RegExp('^asked-' + mode + '-\\[\\?997;1n\\s*$'));
    const screen = mode === 'alternate' ? '\\033[?1049h\\033[H' : '';
    await colours('dark');
    await page.keyboard.type(`${wipe}; stty -echo raw min 1 time 0; printf '${screen}\\033[?2031h\\033[?996n'; a=$(dd bs=64 count=1 2>/dev/null); printf 'asked-${mode}-%s\\r\\n' "$(printf %s "$a" | tr -d '\\033')"; b=$(dd bs=64 count=1 2>/dev/null); printf '\\033[?2031l'; stty sane; echo "told-$(printf %s "$b" | tr -d '\\033')"\n`, { delay: 1 });
    await askedNow.waitFor();
    if (mode !== 'live') {
      await page.reload();
      await askedNow.waitFor();
      await host.locator('.xterm-helper-textarea').focus();
    }
    await colours('light');
    await row(/^told-\[\?997;2n\s*$/).waitFor();
    await colours('dark');
    await page.keyboard.type('echo quiet-after\n', { delay: 1 });
    await row(/^quiet-after\s*$/).waitFor();
    assert.equal(await rows.getByText('997;1n').count(), 1, 'nothing is written to a program that asked no more');
  }
  console.log('PASS: the terminal keeps its own colours, the window its own, and a program hears what is drawn.');
} finally {
  await stack.close();
}
