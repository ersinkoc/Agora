// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { useRootMark } from './rootMark';

let root: Root;
const has = () => document.documentElement.hasAttribute('data-has-phone');
const seen: boolean[] = [];
function Part({ on }: { on?: boolean }) { useRootMark('phone', on); return <i ref={(el) => { if (el) queueMicrotask(() => seen.push(has())); }} />; }

beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; root = createRoot(document.createElement('div')); seen.length = 0; });
afterEach(() => act(() => root.unmount()));

it('the root says a part is there from its first drawing until it goes', async () => {
  expect(has()).toBe(false);
  await act(async () => root.render(<Part />));
  expect(seen).toEqual([true]);
  act(() => root.render(<Part on={false} />));
  expect(has()).toBe(false);
  act(() => root.render(<Part on />));
  act(() => root.render(null));
  expect(has()).toBe(false);
});

it('one that takes the place of another, or stands beside it, leaves no gap and no rest', () => {
  act(() => root.render(<Part key="a" />));
  act(() => root.render(<Part key="b" />));
  expect(has()).toBe(true);
  act(() => root.render(<><Part key="b" /><Part key="c" /></>));
  act(() => root.render(<Part key="c" />));
  expect(has()).toBe(true);
  act(() => root.render(null));
  expect(has()).toBe(false);
});
