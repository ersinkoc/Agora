// @vitest-environment jsdom
// t-18886: a request's text that goes on below its edge says so until its end was in sight.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { MoreBelow } from './MoreBelow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root, host: HTMLElement, watches: Watch[];
interface Watch { tell: (...inSight: boolean[]) => void; room: (px: number, inSight?: boolean) => void; over: boolean }
beforeEach(() => {
  watches = [];
  vi.stubGlobal('IntersectionObserver', class {
    me: Watch; seen: Element[] = [];
    constructor(cb: (e: object[]) => void) {
      // The text is watched first, its end after it.
      const text = (px: number) => ({ target: this.seen[0], isIntersecting: px > 0, intersectionRect: { height: px } });
      this.me = { over: false, room: (px, inSight) => act(() => { if (!this.me.over) cb([text(px), ...(inSight === undefined ? [] : [{ isIntersecting: inSight }])]); }), tell: (...inSight) => act(() => { if (!this.me.over) cb(inSight.map((isIntersecting) => ({ isIntersecting }))); }) };
      watches.push(this.me);
    }
    observe(el: Element) { this.seen.push(el); }
    disconnect() { this.me.over = true; }
  });
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });
const draw = (words: string) => act(() => root.render(<div role="dialog"><div>{words}<MoreBelow key={words} /></div></div>));
const said = () => !!host.querySelector('[data-more-below]');

it('says that there is more until the end was in sight, and not again after it', () => {
  draw('long'); watches[0]!.tell(false); expect(said()).toBe(true);
  watches[0]!.tell(true); expect(said()).toBe(false); expect(watches[0]!.over).toBe(true);
});
it('a text that fits at first and then outgrows its room says so', () => {
  draw('short'); watches[0]!.tell(true); expect(said()).toBe(false); expect(watches[0]!.over).toBe(false);
  watches[0]!.tell(false); expect(said()).toBe(true);
  watches[0]!.tell(true); expect(said()).toBe(false);
});
it('goes by the newest word when several come at once', () => {
  draw('quick'); watches[0]!.tell(true, false); expect(said()).toBe(true);
});
it('other words after the end was seen are watched anew', () => {
  draw('one'); watches[0]!.tell(false); watches[0]!.tell(true); expect(said()).toBe(false);
  draw('two'); watches.at(-1)!.tell(false); expect(said()).toBe(true);
});
it('comes only where a line of the text has room above it', () => {
  draw('low'); watches[0]!.room(0, false); expect(said()).toBe(false);
  watches[0]!.room(30); expect(said()).toBe(false); // under the title: the line alone would fill it
  watches[0]!.room(56); expect(said()).toBe(true);
  watches[0]!.room(10); expect(said()).toBe(false);
});
it('a box that gets lower while it is wholly in sight is looked at anew', () => {
  let resized = () => {}, over = false, high = 300;
  vi.stubGlobal('ResizeObserver', class { constructor(cb: () => void) { resized = () => act(cb); } observe() {} disconnect() { over = true; } });
  const box = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(() => ({ height: high }) as DOMRect);
  draw('shrinks'); resized(); expect(watches).toHaveLength(1); // its first word on the size: nothing new
  watches[0]!.room(300, false); expect(said()).toBe(true);
  high = 20; resized(); expect(watches[0]!.over).toBe(true); expect(watches).toHaveLength(2);
  watches[1]!.room(20, false); expect(said()).toBe(false);
  high = 300; resized(); watches[2]!.room(300, false); expect(said()).toBe(true);
  watches[2]!.tell(true); expect(said()).toBe(false); expect(over).toBe(true); // read to its end: no more watching
  box.mockRestore();
});
it('a title that scrolls with the text is not counted as text', () => {
  const box = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) { return { top: this.id === 'facts' ? 60 : 10, height: 300 } as DOMRect; });
  act(() => root.render(<div role="dialog"><h2>Who</h2><p id="facts">long</p><MoreBelow from="facts" /></div>));
  watches[0]!.room(90, false); expect(said()).toBe(false); // 50 of them are the title's
  watches[0]!.room(110); expect(said()).toBe(true);
  box.mockRestore();
});
it('a request on a page says nothing: the page scrolls', () => {
  act(() => root.render(<main><div>long<MoreBelow /></div></main>));
  expect(watches).toHaveLength(0); expect(said()).toBe(false);
});
it('without an observer nothing is said', () => {
  vi.stubGlobal('IntersectionObserver', undefined); draw('old'); expect(said()).toBe(false);
});
