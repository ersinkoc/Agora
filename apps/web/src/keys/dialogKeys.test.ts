// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { installDialogKeys } from './dialogKeys';

let uninstall: () => void;
beforeEach(() => {
  document.body.innerHTML = '<div role="dialog"><button></button></div><textarea></textarea>';
  uninstall = installDialogKeys(window);
});
afterEach(() => { uninstall(); document.body.replaceChildren(); });

function key(target: Element, key: string, repeat = false, type = 'keydown') {
  return target.dispatchEvent(new KeyboardEvent(type, { key, repeat, bubbles: true, cancelable: true }));
}

it.each(['Enter', 'Escape', ' '])('holds %j in the dialog until release', value => {
  const button = document.querySelector('button')!;
  const field = document.querySelector('textarea')!;
  const input = vi.fn();
  field.addEventListener('keydown', input);
  expect(key(button, value)).toBe(true);
  expect(key(button, value, true)).toBe(true);
  button.parentElement!.remove();
  expect(key(field, value, true)).toBe(false);
  expect(input).not.toHaveBeenCalled();
  expect(key(field, 'a', true)).toBe(true);
  key(field, value, false, 'keyup');
  expect(key(field, value, true)).toBe(true);
  expect(input).toHaveBeenCalledTimes(2);
});

it('keeps new presses and ordinary terminal repeats after a missed release', () => {
  const button = document.querySelector('button')!;
  button.parentElement!.setAttribute('role', 'alertdialog');
  const field = document.querySelector('textarea')!;
  key(button, 'Enter');
  expect(key(field, 'Enter', true)).toBe(false);
  expect(key(field, 'Enter')).toBe(true);
  expect(key(field, 'Enter', true)).toBe(true);
  key(button, 'Escape');
  window.dispatchEvent(new Event('blur'));
  expect(key(field, 'Escape', true)).toBe(false);
  expect(key(field, 'Escape')).toBe(true);
  expect(key(field, 'Escape', true)).toBe(true);
});
