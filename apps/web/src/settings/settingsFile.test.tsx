// @vitest-environment jsdom
// t-5516 step 8: Advanced saves the settings file and applies a chosen one, saying what it came to; a file over the cap is never read.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { idleMinutes, setIdleMinutes } from '../net/idle';
import { AdvancedSection } from '../shell/places/settings/SelfSections';
import { SETTINGS_FILE_MAX } from './transfer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  localStorage.clear();
  setLanguage('en');
  setIdleMinutes(0);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => root.render(<AdvancedSection />));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setIdleMinutes(0);
  vi.restoreAllMocks();
});

const button = (text: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === text) as HTMLButtonElement;
const choose = async (file: File) => {
  const input = host.querySelector('[data-settings-file] input[type="file"]') as HTMLInputElement;
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  await act(async () => { input.dispatchEvent(new Event('change', { bubbles: true })); await Promise.resolve(); await new Promise((r) => setTimeout(r, 0)); });
};
const said = () => host.querySelector('[data-settings-file-said]');

describe('Settings file in Advanced', () => {
  it('saves the file', () => {
    const blobs: Blob[] = [];
    URL.createObjectURL = vi.fn((b: Blob) => { blobs.push(b); return 'blob:x'; }) as typeof URL.createObjectURL;
    URL.revokeObjectURL = vi.fn();
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
    act(() => button('Export settings').click());
    expect(blobs).toHaveLength(1);
    expect(clicked).toHaveBeenCalledTimes(1);
  });

  it('applies a chosen file and says what it came to', async () => {
    const text = JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'idle-lock': 10, 'background-notifications': 'named', nope: 1 } });
    await choose(new File([text], 'agora-settings.json', { type: 'application/json' }));
    expect(idleMinutes()).toBe(10);
    expect(said()?.getAttribute('role')).toBe('status');
    expect(said()?.textContent).toBe('Applied 1 setting. Not applied, as this browser has to allow it first: Notifications in the background. 1 setting this version does not know was left out.');
  });

  it('refuses a file over the cap, or one it cannot read, and changes nothing', async () => {
    await choose(new File(['x'.repeat(SETTINGS_FILE_MAX + 1)], 'big.json'));
    expect(said()?.textContent).toBe('This is not a settings file this version of Agora can read. Nothing was changed.');
    await choose(new File(['{"kind":"agora-keys"}'], 'keys.json'));
    expect(said()?.textContent).toContain('Nothing was changed');
    expect(idleMinutes()).toBe(0);
  });

  it('ignores superseded or post-unmount file reads', async () => {
    let resolveSlow!: (s: string) => void;
    const slow = new File(['{}'], 'slow.json');
    slow.text = () => new Promise<string>((res) => { resolveSlow = res; });

    const input = host.querySelector('[data-settings-file] input[type="file"]') as HTMLInputElement;
    await act(async () => {
      Object.defineProperty(input, 'files', { value: [slow], configurable: true });
      input.dispatchEvent(new Event('change', { bubbles: true }));
      Object.defineProperty(input, 'files', { value: [new File(['x'.repeat(SETTINGS_FILE_MAX + 1)], 'big.json')], configurable: true });
      input.dispatchEvent(new Event('change', { bubbles: true }));
    });
    const statusAfterBig = said()?.textContent;

    await act(async () => {
      resolveSlow(JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'idle-lock': 30 } }));
      await Promise.resolve();
    });
    expect(idleMinutes()).toBe(0);
    expect(said()?.textContent).toBe(statusAfterBig);
  });
});
