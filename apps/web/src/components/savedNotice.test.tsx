// @vitest-environment jsdom
// t-13191: the desktop app says where a saved file went, or that it was not saved.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { installDesktopSaved, savedFile } from '../net/desktopSaved';
import { SAVED_FOR, SavedNotice } from './SavedNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
type Shell = Window & { __agoraSaved?: (raw: unknown) => void };
const app = () => ({ isTauri: true, __TAURI_INTERNALS__: { invoke: () => Promise.resolve() } }) as unknown as Shell;

let host: HTMLElement;
let root: Root;
beforeEach(() => { vi.useFakeTimers(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); act(() => root.render(<SavedNotice />)); });
afterEach(() => { act(() => { savedFile.close(); root.unmount(); }); host.remove(); vi.useRealTimers(); });
// Fluent puts invisible marks around what it fills in.
const said = () => host.querySelector('[data-saved-notice]')?.textContent?.replace(/[\u2068\u2069]/g, '');

it('is there only inside the desktop app', () => {
  const browser = {} as Shell;
  installDesktopSaved(browser);
  expect(browser.__agoraSaved).toBeUndefined();
});

it('says where the file went and goes by itself', () => {
  const w = app();
  installDesktopSaved(w);
  act(() => w.__agoraSaved!({ name: 'theme (1).json', folder: 'Downloads', ok: true }));
  expect(said()).toBe('Saved theme (1).json in Downloads.');
  act(() => { vi.advanceTimersByTime(SAVED_FOR); });
  expect(said()).toBeUndefined();
});

it('keeps a failure until it is closed, and a later end replaces it', () => {
  const w = app();
  installDesktopSaved(w);
  act(() => w.__agoraSaved!({ name: 'a.md', folder: 'Downloads', ok: false }));
  act(() => { vi.advanceTimersByTime(SAVED_FOR * 10); });
  expect(said()).toContain('a.md was not saved in Downloads.');
  act(() => (host.querySelector('button') as HTMLElement).click());
  expect(said()).toBeUndefined();
  act(() => { w.__agoraSaved!({ name: 'a.md', folder: 'Downloads', ok: false }); w.__agoraSaved!({ name: 'b.md', folder: 'Downloads', ok: true }); });
  expect(said()).toBe('Saved b.md in Downloads.');
});

it('ignores what is not such a call', () => {
  const w = app();
  installDesktopSaved(w);
  for (const raw of [undefined, null, 'x', {}, { name: '', folder: 'd', ok: true }, { name: 'a', folder: 'd', ok: 'yes' }]) act(() => w.__agoraSaved!(raw));
  expect(said()).toBeUndefined();
});
