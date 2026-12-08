// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FileManager } from './FileManager';
import { FilesView } from './FilesView';
import { setLanguage, t } from '../i18n';

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

describe.each(['Files viewer', 'File Manager preview'])('%s', (surface) => {
  it.each([
    ['escapes a literal CR at EOF', 'first\r\nlast\r', ['first', 'last\\u{d}'], true],
    ['does not escape CRLF', 'first\r\nlast\r\n', ['first', 'last'], false],
    ['draws an empty file without a hidden-character notice', '', [' '], false],
  ] as const)('%s', async (_label, text, lines, hidden) => {
    const data = new TextEncoder().encode(text);
    const files = {
      list: async () => [{ name: 'sample.txt', isDir: false, size: data.length }],
      read: async () => data,
    };
    await act(async () => root.render(surface === 'Files viewer' ? <FilesView files={files} /> : <FileManager files={files} rootName="Workspace" />));
    const row = host.querySelector<HTMLElement>('[data-path="sample.txt"]');
    expect(row).not.toBeNull();
    await act(async () => row?.click());
    const region = host.querySelector('[role="region"][aria-label="sample.txt"]');
    expect(region).not.toBeNull();
    expect(Array.from(region?.querySelectorAll('span.whitespace-pre') ?? [], (el) => el.textContent)).toEqual(lines);
    expect(host.textContent?.includes(t('code-hidden-characters'))).toBe(hidden);
  });
});
