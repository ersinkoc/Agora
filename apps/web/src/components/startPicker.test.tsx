// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { StartPicker } from './StartPicker';

it('keeps the list open when a neighboring field scrolls and closes it when the picker scrolls', () => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  try {
    act(() => root.render(<div role="dialog">
      <StartPicker items={[{ value: 'laptop', label: 'Laptop' }]} value="laptop" label="Machine" onChange={() => {}} />
      <input aria-label="Working folder" />
    </div>));
    const picker = host.querySelector('button')!;
    act(() => picker.click());
    expect(picker.getAttribute('aria-expanded')).toBe('true');

    act(() => host.querySelector('input')!.dispatchEvent(new Event('scroll')));
    expect(picker.getAttribute('aria-expanded')).toBe('true');

    act(() => host.dispatchEvent(new Event('scroll')));
    expect(picker.getAttribute('aria-expanded')).toBe('false');
  } finally {
    act(() => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});
