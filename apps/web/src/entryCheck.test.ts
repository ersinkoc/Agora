// @vitest-environment jsdom
// A page whose window script the browser dropped starts again once, never in a loop, and nothing else makes it reload.
import { beforeEach, expect, it } from 'vitest';
import source from './entryCheck.js?raw';

const OWN = `${location.origin}/assets/entryCheck-a.js`;
const ENTRY = `${location.origin}/assets/index-a.js`;
let kept: Record<string, string>;
let reloads: number;
let asked: unknown[][];
const storage = { getItem: (k: string) => kept[k] ?? null, setItem: (k: string, v: string) => { kept[k] = v; }, removeItem: (k: string) => { delete kept[k]; } };
const answers = () => Promise.resolve({ status: 404 });
interface Opening { store?: unknown; list?: Record<string, number | undefined>; hub?: () => Promise<unknown>; language?: string; words?: Record<string, string> }
// The file as the page runs it: a classic script, on a page that has loaded. `list` is the page's own list of loaded files with their status.
const open = async ({ store = storage, list = { [OWN]: 200 }, hub = answers, language = 'en', words = {} }: Opening = {}) => {
  const own = document.createElement('script');
  own.src = OWN;
  Object.assign(own.dataset, words);
  new Function('performance', 'location', 'sessionStorage', 'navigator', 'fetch', 'document', source)(
    { getEntriesByName: (name: string) => name in list ? [{ responseStatus: list[name] }] : [] }, { reload: () => { reloads += 1; } }, store, { language },
    (...call: unknown[]) => { asked.push(call); return hub(); },
    new Proxy(document, { get: (d, k) => { const v = k === 'currentScript' ? own : Reflect.get(d, k, d); return typeof v === 'function' ? v.bind(d) : v; } }));
  await new Promise((r) => setTimeout(r));
};
const page = (drawn = '') => {
  document.body.innerHTML = `<script type="module" src="chrome-extension://x/y.js"></script><script type="module" src="/assets/index-a.js"></script><div id="root">${drawn}</div>`;
};
const button = () => document.querySelector('button');
beforeEach(() => { kept = {}; reloads = 0; asked = []; page(); });

it('reloads once when the script never came and nothing is drawn, then only shows a button that reloads', async () => {
  await open();
  expect([reloads, asked]).toEqual([1, [[ENTRY, { cache: 'reload' }]]]);
  page();
  await open();
  expect([reloads, asked.length]).toEqual([1, 1]);
  button()?.click();
  expect(reloads).toBe(2);
});

it('leaves a page alone whose script came, drawn or not, and may help again after it', async () => {
  const came = { [OWN]: 200, [ENTRY]: 200 };
  await open({ list: came });
  page('<main></main>');
  await open();
  expect([reloads, button()]).toEqual([0, null]);
  page();
  await open();
  page('<main></main>');
  await open({ list: came });
  page();
  await open();
  expect(reloads).toBe(2);
});

it('takes a request without an answer (status 0) for a script that never came, and a 404 or no status for an answer', async () => {
  for (const status of [404, undefined]) await open({ list: { [OWN]: status, [ENTRY]: status } });
  expect([reloads, button()]).toEqual([0, null]);
  await open({ list: { [OWN]: 200, [ENTRY]: 0 } });
  expect(reloads).toBe(1);
});

it('does nothing where the list does not even name this script', async () => {
  for (const list of [{}, { [OWN]: 0 }]) for (let n = 0; n < 3; n += 1) { page(); await open({ list }); }
  expect([reloads, button(), asked]).toEqual([0, null, []]);
});

it('stays on the page with its button while the hub does not answer, and may still try by itself at the next opening', async () => {
  await open({ hub: () => Promise.reject(new TypeError('Failed to fetch')) });
  expect([reloads, !!button(), kept]).toEqual([0, true, {}]);
  page();
  await open();
  expect(reloads).toBe(1);
});

it('does not reload a window that drew while the hub was asked', async () => {
  await open({ hub: () => { document.getElementById('root')?.replaceChildren(document.createElement('main')); return answers(); } });
  expect([asked.length, reloads]).toEqual([1, 0]);
});

it('never reloads by itself where it cannot remember that it did', async () => {
  const refuses = () => { throw new Error('SecurityError'); };
  await open({ store: { getItem: refuses, setItem: refuses, removeItem: refuses } });
  page();
  await open({ store: { ...storage, setItem: refuses } });
  expect([reloads, !!button()]).toEqual([0, true]);
});

it('names the button for a screen reader in the browser\'s language, else in English', async () => {
  const heard: unknown[] = [];
  for (const language of ['tr-TR', 'en-GB', 'de']) {
    page();
    await open({ language, words: { en: 'one', tr: 'iki' } });
    heard.push([button()?.getAttribute('aria-label'), button()?.lang]);
    kept = {};
  }
  expect(heard).toEqual([['iki', 'tr'], ['one', 'en'], ['one', 'en']]);
});

it('stays a small classic script', () => {
  expect(source.length).toBeLessThan(3200);
  expect(source).not.toMatch(/^\s*(import|export)\b/m);
});
