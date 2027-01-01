// @vitest-environment jsdom
// t-18060: a long list learns from what it measured how high its parts out of sight are, and the row in sight keeps its place meanwhile.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ExplorerRows } from './ExplorerRows';
import { holdSight, keepSight, RESTS_MS } from './sightKeeper';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
type Watch = { tell: (entries: unknown[]) => void; seen: Set<Element> };
const areas = new Set<Watch>(), sizes = new Set<Watch>();
const observer = (all: Set<Watch>) => class {
  private watch: Watch;
  constructor(tell: Watch['tell']) { this.watch = { tell, seen: new Set() }; all.add(this.watch); }
  observe(el: Element) { this.watch.seen.add(el); }
  disconnect() { all.delete(this.watch); }
};
// What the observers ask for is drawn at the next frame.
let frames: FrameRequestCallback[] = [];
const frame = () => act(() => { for (const f of frames.splice(0)) f(0); });
const tell = (all: Set<Watch>, el: Element, entry: object) => { act(() => { for (const w of [...all]) if (w.seen.has(el)) w.tell([{ target: el, ...entry }]); }); frame(); };
const items = Array.from({ length: 36 }, (_, i) => `row-${i}`);
let viewport: HTMLElement, root: Root;
const draw = (look: string, count = items.length) => act(() => root.render(<ExplorerRows items={items.slice(0, count)} idOf={id => id} renderRow={id => <li data-row={id}>{id}</li>} viewport={viewport} windowed look={look} />));
const spacer = (n: number) => viewport.querySelector<HTMLElement>(`[data-explorer-spacer="${n}"]`)!;
const near = (n: number, isIntersecting = true) => tell(areas, spacer(n), { isIntersecting });
const measure = (n: number, height: number) => tell(sizes, spacer(n), { contentRect: { height } });
const size = (n: number) => spacer(n).style.minBlockSize;

beforeEach(() => {
  vi.stubGlobal('IntersectionObserver', observer(areas)); vi.stubGlobal('ResizeObserver', observer(sizes));
  frames = []; vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => frames.push(f));
  viewport = document.createElement('div'); document.body.append(viewport); root = createRoot(viewport); draw('tiles');
});
afterEach(() => { act(() => root.unmount()); viewport.remove(); areas.clear(); sizes.clear(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('takes the look\'s own estimate until a part was measured, then that part\'s, and stays with it', () => {
  expect(size(0)).toContain('--explorer-row-size');
  near(2); measure(2, 960);
  expect([size(0), size(1)]).toEqual(['960px', '960px']);
  near(1); measure(1, 1200);
  expect(size(0)).toBe('960px');
  near(1, false); expect(size(1)).toBe('1200px'); // its own height once it is known
});

it('knows nothing of another look', () => {
  near(2); measure(2, 960); near(2, false);
  expect(size(2)).toBe('960px');
  draw('table');
  expect(size(0)).toContain('--explorer-row-size'); expect(size(2)).toContain('--explorer-row-size');
});

it('forgets the height of a part that is gone, also for the rows that stand there later', () => {
  near(0); measure(0, 600); near(1); measure(1, 600); near(2); measure(2, 1800); near(0, false); near(1, false); near(2, false);
  expect(size(2)).toBe('1800px');
  draw('tiles', 24); draw('tiles', 25);
  expect(size(2)).toBe('50px');
  draw('tiles');
  expect(size(2)).toBe('600px');
});

/** The rows of the last part stand below whatever the parts above take; `above` is that height, `all` the whole list's (else 960 px more). */
function laidOut(above: () => number, all = () => above() + 960) {
  let top = viewport.scrollTop;
  const max = () => Math.max(0, all() - 500);
  vi.spyOn(viewport, 'scrollHeight', 'get').mockImplementation(all);
  vi.spyOn(viewport, 'clientHeight', 'get').mockReturnValue(500);
  vi.spyOn(viewport, 'scrollTop', 'get').mockImplementation(() => (top = Math.min(top, max())));
  vi.spyOn(viewport, 'scrollTop', 'set').mockImplementation(v => { top = Math.max(0, Math.min(v, max())); });
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const row = Number((this as HTMLElement).dataset?.row?.slice(4) ?? NaN);
    return { top: this === viewport || Number.isNaN(row) ? 0 : above() + (row - 24) * 80 - viewport.scrollTop } as DOMRect;
  });
}

it('keeps the row in sight where it is when the parts above turn out lower', () => {
  near(2); viewport.scrollTop = 2400;
  laidOut(() => (size(0) === '960px' ? 1920 : 2400));
  measure(2, 960);
  expect(viewport.scrollTop).toBe(1920);
});

it('stays at the end when the list gets lower there: the browser has moved it already', () => {
  near(2); viewport.scrollTop = 2860;
  laidOut(() => (size(0) === '960px' ? 2300 : 2400));
  measure(2, 960);
  expect(viewport.scrollTop).toBe(2760);
});

it('keeps its guess for the parts not drawn yet when the part it came from goes, and takes another in another look', () => {
  near(2); measure(2, 1800); near(1); measure(1, 600); near(2, false);
  expect(size(0)).toBe('1800px');
  draw('tiles', 24); // the last part goes, the person is in the one before it
  expect(size(0)).toBe('1800px');
  draw('line', 24); measure(1, 480);
  expect(size(0)).toBe('480px');
});

it('goes on to the end when it was sent there over parts not drawn yet, and a short list stays at its top', () => {
  let height = 3360;
  viewport.scrollTop = 2860; laidOut(() => 2400, () => height + (spacer(2).dataset.windowVisible === 'true' ? 640 : 0));
  near(2); expect(viewport.scrollTop).toBe(3500); // no row was drawn before
  near(2, false); viewport.scrollTop = 0; height = 400; near(2);
  expect(viewport.scrollTop).toBe(0);
});

it('stays at the end also with a row in sight, and writes nothing where the end did not move', () => {
  near(1); viewport.scrollTop = 1900; laidOut(() => 2400, () => 2400 + (spacer(2).dataset.windowVisible === 'true' ? 100 : 0));
  near(2); expect(viewport.scrollTop).toBe(2000); // the last part is 100 px higher than it was guessed
  viewport.scrollTop = 1999.25;
  const set = vi.spyOn(viewport, 'scrollTop', 'set'); set.mockClear();
  near(0);
  expect(set).not.toHaveBeenCalled();
});

it('puts the view back when the browser cut its place short while the parts were drawn', () => {
  // WebKit lays the list out in the middle of the change, when the old parts have gone and the new ones are not there yet.
  near(1); laidOut(() => 2400, () => 2500);
  for (const before of [2000, 1900, 300]) { // at the end, with a row in sight, with none
    viewport.scrollTop = before;
    keepSight(viewport, {}, () => { viewport.scrollTop = before - 200; });
    frame();
    expect(viewport.scrollTop).toBe(before);
  }
});

it('writes no place while the view glides, keeps the row in sight by a margin, and scrolls by it once the view rests', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    let above = 2400;
    near(2); viewport.scrollTop = 2400;
    const content = viewport.firstElementChild as HTMLElement;
    const own = parseFloat(getComputedStyle(content).marginTop); // what it has by its style stays
    const margin = () => (content.style.marginTop ? parseFloat(content.style.marginTop) - own : 0);
    laidOut(() => above + margin(), () => above + margin() + 4000);
    const row = () => viewport.querySelector('[data-row="row-30"]')!.getBoundingClientRect().top;
    const glide = (by: number) => { viewport.scrollTop += by; viewport.dispatchEvent(new Event('scroll')); };
    glide(-40);
    const seen = row();
    const set = vi.spyOn(viewport, 'scrollTop', 'set'); set.mockClear();
    for (const more of [70, 30]) { keepSight(viewport, {}, () => { above += more; }); frame(); }
    expect([row(), margin()]).toEqual([seen, -100]);
    expect(set).not.toHaveBeenCalled();
    glide(-40); // the glide goes on, as far as it was going
    vi.advanceTimersByTime(RESTS_MS - 1);
    expect(margin()).toBe(-100);
    // The page was busy that long: the step of the next frame says that the glide goes on.
    vi.advanceTimersByTime(1);
    glide(0); frame(); frame();
    expect([margin(), set.mock.calls.length]).toEqual([-100, 2]);
    vi.advanceTimersByTime(RESTS_MS);
    frame(); frame();
    expect([row(), content.style.marginTop, viewport.scrollTop]).toEqual([seen + 40, '', 2420]);
    // At rest a change is put right at once, as before; our own step is no glide.
    viewport.dispatchEvent(new Event('scroll'));
    const rested = row();
    keepSight(viewport, {}, () => { above += 50; }); frame();
    expect([row(), content.style.marginTop, viewport.scrollTop]).toEqual([rested, '', 2470]);
    // `scrollend` says it sooner than the time does.
    viewport.dispatchEvent(new Event('scroll'));
    glide(-10);
    keepSight(viewport, {}, () => { above -= 20; }); frame();
    expect(margin()).toBe(20);
    viewport.dispatchEvent(new Event('scrollend'));
    expect([content.style.marginTop, viewport.scrollTop]).toEqual(['', 2440]);
  } finally { vi.useRealTimers(); }
});

it('writes nothing while the view is pulled beyond its end or its top, as a finger does on a phone', () => {
  near(1); laidOut(() => 2400, () => 2500);
  let top = 0; vi.spyOn(viewport, 'scrollTop', 'get').mockImplementation(() => top);
  const set = vi.spyOn(viewport, 'scrollTop', 'set');
  for (top of [2060, -60]) {
    set.mockClear();
    keepSight(viewport, {}, () => { top += top > 0 ? -30 : 30; });
    frame();
    expect(set, String(top)).not.toHaveBeenCalled(); // it comes back by itself, and a place written now would stop it
  }
});

it('gives the view its own way of anchoring back, also when a change fails', () => {
  viewport.style.overflowAnchor = 'none'; near(2);
  expect(viewport.style.overflowAnchor).toBe('none');
  keepSight(viewport, {}, () => { throw new Error('a change that fails'); });
  viewport.style.overflowAnchor = '';
  expect(frame).toThrow('a change that fails');
  expect(viewport.style.overflowAnchor ?? '').toBe('');
});

it('puts right only what its own change moves: nothing is left over for a later one', () => {
  let above = 2400;
  near(2); measure(2, 960); viewport.scrollTop = 2400; laidOut(() => above);
  measure(2, 960); // nothing new
  above = 2520; viewport.scrollTop = 2600; // rows came above, and the person went elsewhere
  near(1);
  expect(viewport.scrollTop).toBe(2600);
  expect(viewport.style.overflowAnchor ?? '').toBe('');
});

it('asks for one frame for all lists in the view, and none is left when they are gone', () => {
  act(() => root.render(<>{['a', 'b'].map(k => <ExplorerRows key={k} items={items} idOf={id => id} renderRow={id => <li>{id}</li>} viewport={viewport} windowed />)}</>));
  const firsts = [...viewport.querySelectorAll('[data-explorer-spacer="0"]')];
  act(() => { for (const el of firsts) for (const w of areas) if (w.seen.has(el)) w.tell([{ target: el, isIntersecting: true }]); });
  expect([firsts.length, frames.length]).toEqual([2, 1]);
  const looked = vi.spyOn(viewport, 'querySelectorAll');
  act(() => root.render(null));
  frame();
  expect(looked).not.toHaveBeenCalled(); // nobody waits any more, so nothing is read or written
  expect(frames).toHaveLength(0);
});

it('never takes a part of a list inside it for one of its own', () => {
  const inner = Array.from({ length: 24 }, (_, i) => `in-${i}`);
  const nested = (look: string) => act(() => root.render(<ExplorerRows items={items} idOf={id => id} viewport={viewport} windowed look={look}
    renderRow={id => <li key={id} data-row={id}>{id === 'row-24' && <ExplorerRows items={inner} idOf={i => i} renderRow={i => <li key={i}>{i}</li>} viewport={viewport} windowed look={look} />}</li>} />));
  nested('tiles'); near(2); nested('line'); // the list looks at its parts anew while the inner one is drawn
  const own = viewport.querySelector('ul')!, inside = own.querySelector<HTMLElement>(':scope ul [data-explorer-spacer="0"]')!;
  expect(inside).not.toBeNull();
  expect([...areas, ...sizes].filter(w => w.seen.has(inside)).length).toBe(2); // its own two observers, not the outer list's too
});

it('never lets the end of the list come above the view while it glides: the browser would pull it there and end the glide', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    near(2);
    const content = viewport.firstElementChild as HTMLElement, px = (words: string) => parseFloat(words) || 0;
    content.style.margin = '0px';
    let above = 2400, below = 960;
    laidOut(() => above + px(content.style.marginTop), () => above + below + px(content.style.marginTop) + px(content.style.paddingBottom));
    viewport.scrollTop = 2850; // the end is at 2860
    const glide = (by: number) => { viewport.scrollTop += by; viewport.dispatchEvent(new Event('scroll')); };
    const row = () => viewport.querySelector('[data-row="row-30"]')!.getBoundingClientRect().top;
    glide(-20);
    const seen = row(), at = viewport.scrollTop;
    // Halfway the old parts are gone and the new ones not there yet, and the list ends up 200 px lower than it was.
    keepSight(viewport, {}, () => { below = 0; expect(viewport.scrollTop).toBe(at); below = 760; });
    frame();
    expect([viewport.scrollTop, row()]).toEqual([at, seen]);
    glide(-240);
    keepSight(viewport, {}, () => { above -= 30; }); frame(); // not taken for a view at its end
    expect([viewport.scrollTop, row()]).toEqual([at - 240, seen + 240]);
    viewport.dispatchEvent(new Event('scrollend'));
    expect([viewport.scrollTop, row(), content.style.marginTop, content.style.paddingBottom]).toEqual([at - 270, seen + 240, '0px', '']);
  } finally { vi.useRealTimers(); }
});

it('goes on to the end after the End key when the parts drawn on the way moved it, unless the person went elsewhere or a control took the key', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    let high = 6500;
    near(2); laidOut(() => 0, () => high); keepSight(viewport, {}, () => {}); frame();
    const press = (key: string, on: Element = viewport, more: KeyboardEventInit = {}) => { const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }); on.dispatchEvent(e); return e; };
    const field = viewport.appendChild(document.createElement('input')), end = viewport.scrollHeight - viewport.clientHeight;
    const after = (then: () => void) => {
      viewport.scrollTop = 1000; viewport.dispatchEvent(new Event('scroll')); viewport.dispatchEvent(new Event('scrollend'));
      then();
      viewport.scrollTop = 5000; viewport.dispatchEvent(new Event('scroll')); viewport.dispatchEvent(new Event('scrollend')); // where the browser took the end to be
      return viewport.scrollTop;
    };
    expect(after(() => press('End'))).toBe(end);
    expect(after(() => {})).toBe(5000); // one press, one end
    expect(after(() => { press('End'); viewport.dispatchEvent(new Event('wheel')); })).toBe(5000);
    expect(after(() => { press('End'); press('ArrowUp'); })).toBe(5000);
    expect(after(() => press('End').preventDefault())).toBe(5000);
    expect(after(() => press('End', field))).toBe(5000);
    expect(after(() => press('End', viewport, { shiftKey: true }))).toBe(5000);
    // A new agent comes while the list glides: the end is where it is then.
    expect(after(() => { press('End'); viewport.scrollTop = 3000; viewport.dispatchEvent(new Event('scroll')); keepSight(viewport, {}, () => { high += 60; }); frame(); })).toBe(end + 60);
  } finally { vi.useRealTimers(); }
});

// t-18714: rows drawn anew for another reason than the list's own parts, here an agent above that begins to ask and takes more lines.
const stand = (tops: Record<string, () => number>) => {
  const box = document.createElement('nav'), list = box.appendChild(document.createElement('ul'));
  list.style.margin = '0px';
  for (const [i, id] of Object.keys(tops).entries()) {
    const row = list.appendChild(document.createElement('li'));
    row.dataset.row = id; row.setAttribute('aria-posinset', String(i + 1));
    row.getBoundingClientRect = () => ({ top: tops[id]!() + (parseFloat(list.style.marginTop) || 0) - box.scrollTop }) as DOMRect;
  }
  document.body.append(box);
  vi.spyOn(box, 'scrollHeight', 'get').mockReturnValue(4000);
  vi.spyOn(box, 'clientHeight', 'get').mockReturnValue(500);
  box.getBoundingClientRect = () => ({ top: 0 }) as DOMRect;
  return { box, list, rows: [...list.children] as HTMLElement[] };
};

it('holds the rows in sight when a row above them gets higher or lower, and leaves the view alone at its top', () => {
  let more = 0;
  const { box } = stand({ a: () => 0, b: () => 800 + more, c: () => 880 + more });
  box.scrollTop = 780;
  for (const [by, to] of [[36, 816], [0, 780]] as const) { const drawn = holdSight(box)!; more = by; drawn(); expect(box.scrollTop).toBe(to); }
  expect(box.style.overflowAnchor ?? '').toBe('');
  box.scrollTop = 0;
  expect(holdSight(box)).toBeUndefined();
});

it('does not follow a row in sight that goes up to the others that ask: its neighbours stay', () => {
  let gone = false;
  const { box, rows: [, b, c, d] } = stand({ a: () => (gone ? 120 : 0), b: () => (gone ? 0 : 800), c: () => (gone ? 920 : 880), d: () => (gone ? 1000 : 960) });
  box.scrollTop = 780;
  const drawn = holdSight(box)!;
  gone = true;
  for (const [row, n] of [[b, 1], [c, 3], [d, 4]] as const) row!.setAttribute('aria-posinset', String(n));
  drawn();
  expect(box.scrollTop).toBe(820); // c and d stand 40 px lower in the list
});

it('does not follow rows that go up together: two neighbours, or an agent with its helpers in a list of their own', () => {
  let gone = false;
  const pair = stand({ a: () => (gone ? 160 : 0), b: () => (gone ? 0 : 800), c: () => (gone ? 80 : 880), d: () => (gone ? 1000 : 960), e: () => (gone ? 1080 : 1040) });
  pair.box.scrollTop = 780;
  const drawn = holdSight(pair.box)!; gone = true;
  for (const [i, n] of [[1, 1], [2, 2], [0, 3]] as const) pair.rows[i]!.setAttribute('aria-posinset', String(n));
  drawn();
  expect(pair.box.scrollTop).toBe(820); // d and e stand 40 px lower
  gone = false;
  const tiles = stand({ a: () => (gone ? 200 : 0), b: () => (gone ? 0 : 800), c: () => (gone ? 1000 : 960), d: () => (gone ? 1080 : 1040) });
  const inner = tiles.rows[1]!.appendChild(document.createElement('ul'));
  for (const i of [1, 2]) { // the helpers keep their numbers, as only their agent goes
    const row = inner.appendChild(document.createElement('li')); row.setAttribute('aria-posinset', String(i));
    row.getBoundingClientRect = () => ({ top: (gone ? 0 : 800) + i * 40 - tiles.box.scrollTop }) as DOMRect;
  }
  tiles.box.scrollTop = 780;
  const redrawn = holdSight(tiles.box)!; gone = true;
  for (const [i, n] of [[1, 1], [0, 2]] as const) tiles.rows[i]!.setAttribute('aria-posinset', String(n));
  redrawn();
  expect(tiles.box.scrollTop).toBe(820);
});

it('holds an agent whose helpers go by themselves: it kept its number, though its neighbour is gone', () => {
  let gone = false;
  const { box, rows: [, , h1, h2, c, d] } = stand({ a: () => 0, b: () => 800, h1: () => 880, h2: () => 960, c: () => (gone ? 880 : 1040), d: () => (gone ? 960 : 1120) });
  box.scrollTop = 780;
  const drawn = holdSight(box)!; gone = true;
  h1!.remove(); h2!.remove(); c!.setAttribute('aria-posinset', '3'); d!.setAttribute('aria-posinset', '4');
  drawn();
  expect(box.scrollTop).toBe(780);
});

it('writes no place for it while the view glides, and pays once it rests; none while a finger pulls the view beyond its end', () => {
  let more = 0;
  const { box, list } = stand({ a: () => 0, b: () => 800 + more, c: () => 880 + more });
  box.scrollTop = 780; holdSight(box)!();
  box.dispatchEvent(new Event('scroll'));
  const set = vi.spyOn(box, 'scrollTop', 'set'); set.mockClear();
  const drawn = holdSight(box)!; more = 36; drawn();
  expect([set.mock.calls.length, list.style.marginTop]).toEqual([0, '-36px']);
  box.dispatchEvent(new Event('scrollend'));
  expect([box.scrollTop, list.style.marginTop]).toEqual([816, '0px']);
  box.scrollTop = 3560;
  expect(holdSight(box)).toBeUndefined();
});
