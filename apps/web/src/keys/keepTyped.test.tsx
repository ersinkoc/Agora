// @vitest-environment jsdom
// t-18744: the machines redraw the page between the browser's `input` event and React's own listener for it. React then writes the old
// value back, sees no change and never tells the field's owner: what was typed is gone.
import { act, useState } from 'react';
import { createPortal, flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { keepTyped } from './keepTyped';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const typed = (el: HTMLInputElement | HTMLTextAreaElement, value: string) => {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')!.set!.call(el, value); // as the browser does it: React's own record does not hear of it
};
const type = (el: HTMLInputElement | HTMLTextAreaElement, value: string, caret = value.length) => act(() => {
  typed(el, value); if (el.type !== 'number') el.setSelectionRange(caret, caret);
  el.dispatchEvent(new InputEvent('input', { bubbles: true }));
});
let tell: (n: number) => void, say: (words: string) => void, heard: string[], root: Root, host: HTMLElement, stop: () => void;
function Page({ where }: { where?: HTMLElement }) {
  const [machines, setMachines] = useState(0), [words, setWords] = useState('');
  tell = setMachines; say = setWords;
  const on = (e: { target: { value: string } }) => { heard.push(e.target.value); setWords(e.target.value); };
  const field = <><p>{machines}</p><input value={words} onChange={on} /><textarea value={words} onChange={on} /><input type="number" value={words} onChange={on} /></>;
  return where ? createPortal(field, where) : field;
}
// What a promise of the machines' answer does when it ends in that moment.
let count = 0;
const redraw = () => flushSync(() => tell(++count));
const field = <K extends 'input' | 'textarea'>(name: K) => document.querySelector(name)!;

beforeEach(() => {
  heard = []; document.body.innerHTML = '<div id="root"></div><div id="beside"></div>'; host = document.getElementById('root')!;
  stop = keepTyped(window); root = createRoot(host); act(() => root.render(<Page />));
});
afterEach(() => { act(() => root.unmount()); window.removeEventListener('input', redraw, true); stop(); });

it('loses what was typed without it: the page is drawn between the event and the listener', () => {
  stop(); window.addEventListener('input', redraw, true);
  type(field('input'), 'a');
  expect([field('input').value, heard]).toEqual(['', []]);
});

it.each(['input', 'textarea'] as const)('keeps what was typed in a field (%s), and the caret where it was', (name) => {
  window.addEventListener('input', redraw, true);
  const el = field(name);
  type(el, 'hello'); type(el, 'heXllo', 3);
  expect([el.value, heard, el.selectionStart, el.selectionEnd]).toEqual(['heXllo', ['hello', 'heXllo'], 3, 3]);
});

it('keeps it in a dialog or a list drawn elsewhere on the page too', () => {
  act(() => root.render(<Page key="2" where={document.getElementById('beside')!} />));
  window.addEventListener('input', redraw, true);
  type(field('input'), 'a');
  expect([field('input').value, heard]).toEqual(['a', ['a']]);
});

it('changes nothing where nothing was lost: each word is heard once, and a field may still refuse one', () => {
  type(field('input'), 'a'); type(field('input'), 'ab');
  expect(heard).toEqual(['a', 'ab']);
  act(() => root.render(<input value="fixed" onChange={() => heard.push('refused')} />));
  type(field('input'), 'other');
  expect([field('input').value, heard.at(-1)]).toEqual(['fixed', 'refused']);
});

it('remembers nothing of an event that never reached its field', () => {
  const halt = (e: Event) => e.stopPropagation();
  document.addEventListener('input', halt, true);
  type(field('input'), 'never heard');
  document.removeEventListener('input', halt, true);
  typed(field('input'), ''); type(field('input'), 'b');
  expect([field('input').value, heard]).toEqual(['b', ['b']]);
});

it('leaves a field alone that the program changes in the same moment: a sent message does not come back', () => {
  type(field('textarea'), 'hello');
  const sent = () => flushSync(() => say(''));
  window.addEventListener('input', sent, true);
  type(field('textarea'), 'hellox');
  window.removeEventListener('input', sent, true);
  expect([field('textarea').value, heard]).toEqual(['', ['hello']]);
});

it('keeps a number, whose old value React does not write down while it has the focus', () => {
  const number = document.querySelector<HTMLInputElement>('input[type=number]')!;
  number.focus();
  window.addEventListener('input', redraw, true);
  type(number, '1'); type(number, '12');
  expect([number.value, heard]).toEqual(['12', ['1', '12']]);
});

it('keeps its hands off letters still being put together by the keyboard', () => {
  window.addEventListener('input', redraw, true);
  const el = field('input');
  act(() => { typed(el, 'ni'); el.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true })); });
  expect([el.value, heard]).toEqual(['', []]);
});
