// @vitest-environment jsdom
// ADR-0173 (t-5974 step 3): a shared folder's work kept too long is said beside its changed files, in both languages, and nothing is
// shown for a folder that keeps nothing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { HeldTooLong } from './HeldTooLong';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setLanguage('en');
});

const NOW = 10 * 3_600_000;

it('says the files uncommitted and for how long, and the commits not pushed', () => {
  act(() => root.render(<HeldTooLong agent={{ heldTooLong: { files: 3, commits: 1, filesSinceMs: NOW - 3 * 3_600_000, commitsSinceMs: NOW - 5 * 3_600_000 } }} now={NOW} />));
  const tag = host.querySelector('[data-held-too-long]');
  expect(tag?.textContent).toBe('3 files uncommitted for 3 hr · 1 commit not pushed');
  expect(tag?.getAttribute('title')).toContain('no agent holds the file');
  act(() => root.render(<HeldTooLong agent={{ heldTooLong: { files: 0, commits: 2 } }} now={NOW} />));
  expect(host.textContent).toBe('2 commits not pushed');
  setLanguage('tr');
  act(() => root.render(<HeldTooLong agent={{ heldTooLong: { files: 1, commits: 0 } }} now={NOW} />));
  expect(host.textContent).toBe('commit edilmemiş 1 dosya');
});

it('shows nothing for a folder that keeps nothing', () => {
  act(() => root.render(<HeldTooLong agent={{}} />));
  expect(host.innerHTML).toBe('');
  act(() => root.render(<HeldTooLong agent={{ heldTooLong: { files: 0, commits: 0 } }} />));
  expect(host.innerHTML).toBe('');
});
