// @vitest-environment jsdom
// t-18886: a request's text that goes on below its edge says so until its end was in sight.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { MoreBelow } from './MoreBelow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root, host: HTMLElement, watches: { tell: (...inSight: boolean[]) => void; over: boolean }[];
beforeEach(() => {
  watches = [];
  vi.stubGlobal('IntersectionObserver', class {
    me: { tell: (...inSight: boolean[]) => void; over: boolean };
    constructor(cb: (e: { isIntersecting: boolean }[]) => void) {
      this.me = { over: false, tell: (...inSight) => act(() => { if (!this.me.over) cb(inSight.map((isIntersecting) => ({ isIntersecting }))); }) };
      watches.push(this.me);
    }
    observe() {}
    disconnect() { this.me.over = true; }
  });
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });
const draw = (words: string) => act(() => root.render(<div>{words}<MoreBelow key={words} /></div>));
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
it('without an observer nothing is said', () => {
  vi.stubGlobal('IntersectionObserver', undefined); draw('old'); expect(said()).toBe(false);
});
