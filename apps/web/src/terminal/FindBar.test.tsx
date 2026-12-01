// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { FindBar } from './FindBar';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('clears terminal highlights when the query is removed', () => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const queries: string[] = [];
  const find = (query: string) => {
    queries.push(query);
    return query === 'needle';
  };
  try {
    act(() => root.render(<FindBar find={find} onClose={() => {}} />));
    const input = host.querySelector('input');
    if (!input) throw new Error('FindBar search input did not mount');
    const type = (query: string) => act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, query);
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    type('needle');
    type('absent');
    expect(input.getAttribute('aria-invalid')).toBe('true');
    type('');
    expect(queries).toEqual(['needle', 'absent', '']);
    expect(input.hasAttribute('aria-invalid')).toBe(false);
  } finally {
    act(() => root.unmount());
    host.remove();
  }
});
