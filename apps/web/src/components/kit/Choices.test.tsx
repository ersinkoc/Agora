// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { DropMenu, PictureChoice } from './Choices';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const items = ['Dark', 'Light', 'System'].map(value => ({ value, label: value, picture: <span>preview</span> }));
function Demo({ disabled }: { disabled?: boolean }) {
  const [value, onChange] = useState('Dark');
  const props = { label: 'Theme', value, onChange, items, disabled };
  return <><PictureChoice {...props} /><DropMenu {...props} /></>;
}

it('keeps focus, name, tick and the menu value with the selected picture', () => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  try {
    act(() => root.render(<Demo />));
    const group = host.querySelector<HTMLElement>('[role=radiogroup]')!;
    expect(group.getAttribute('aria-label')).toBe('Theme');
    const chosen = () => group.querySelector<HTMLButtonElement>('[aria-checked=true]')!;
    chosen().focus();
    for (const [key, name] of [['ArrowLeft','System'], ['ArrowRight','Dark'], ['ArrowDown','Light'], ['ArrowUp','Dark'], ['End','System'], ['Home','Dark']] as const) {
      act(() => { chosen().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })); });
      expect(document.activeElement).toBe(chosen());
      expect([...group.querySelectorAll('[tabindex="0"]')]).toEqual([chosen()]);
      expect(chosen().querySelector('[aria-hidden=true]')?.textContent).toBe('preview');
      expect(chosen().querySelector('.kit-picture__tick')).toBeTruthy();
      expect(chosen().childNodes[1]?.textContent).toBe(name);
      expect(host.querySelector('[aria-haspopup=menu]')?.getAttribute('aria-label')).toBe('Theme ' + name);
    }
    act(() => root.render(<Demo disabled />));
    expect(host.querySelector('button:enabled')).toBeNull();
  } finally {
    act(() => root.unmount());
    host.remove();
  }
});
