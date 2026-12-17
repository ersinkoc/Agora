// @vitest-environment jsdom
import { act, useRef, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useSelectionSlide } from './useSelectionSlide';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });

// Three items stacked 40 px apart in a box at (0, 0); `current` marks the chosen one, as the rail's aria-current does.
function List({ onPick }: { onPick: (pick: (i: number) => void) => void }) {
  const [at, setAt] = useState(0);
  const box = useRef<HTMLElement | null>(null);
  useSelectionSlide(box, '[data-current]', at, 'ghost');
  onPick(setAt);
  return <nav ref={box}>{[0, 1, 2].map((i) => <button key={i} type="button" data-i={i} data-current={i === at ? '' : undefined}>{i}</button>)}</nav>;
}

function withMotion(duration: string) {
  const real = window.getComputedStyle;
  vi.spyOn(window, 'getComputedStyle').mockImplementation((el) => {
    const s = real(el);
    return { ...s, getPropertyValue: (name: string) => (name === '--duration-2' ? duration : name === '--ease-spring' ? 'linear' : s.getPropertyValue(name)) } as CSSStyleDeclaration;
  });
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const i = Number(this.dataset.i ?? -1);
    return (i < 0 ? { left: 0, top: 0, width: 60, height: 200 } : { left: 4, top: 8 + i * 40, width: 52, height: 36 }) as DOMRect;
  });
  const animate = vi.fn((frames: Keyframe[]) => ({ frames, finished: new Promise(() => {}) }));
  (HTMLElement.prototype as unknown as { animate: unknown }).animate = animate;
  return animate;
}

describe('the selection slide', () => {
  it('moves a ghost of the mark from the item chosen before to the one chosen now, and remembers only on the first render', () => {
    const animate = withMotion('200ms');
    let pick: (i: number) => void = () => {};
    act(() => root.render(<List onPick={(p) => { pick = p; }} />));
    expect(host.querySelector('.ghost')).toBeNull();
    act(() => pick(2));
    const ghost = host.querySelector<HTMLElement>('.ghost');
    expect(ghost?.getAttribute('aria-hidden')).toBe('true');
    // Drawn over the new item (top 8 + 2 × 40), started at the old one's place (80 px higher).
    expect([ghost?.style.left, ghost?.style.top, ghost?.style.width, ghost?.style.height]).toEqual(['4px', '88px', '52px', '36px']);
    expect(animate.mock.calls[0]?.[0]).toEqual([{ transform: 'translate(0px, -80px) scale(1, 1)' }, { transform: 'none' }]);
    expect(host.querySelector('nav')?.hasAttribute('data-sliding')).toBe(true);
  });

  it('draws nothing when motion is off (reduced motion and the Motion setting make the durations 0)', () => {
    const animate = withMotion('0ms');
    let pick: (i: number) => void = () => {};
    act(() => root.render(<List onPick={(p) => { pick = p; }} />));
    act(() => pick(1));
    expect(host.querySelector('.ghost')).toBeNull();
    expect(host.querySelector('nav')?.hasAttribute('data-sliding')).toBe(false);
    expect(animate).not.toHaveBeenCalled();
  });
});
