// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ScreenPasswordSettings } from '../components/Locks';
import { chooseLanguage, setLanguage, t } from '../i18n';
import type { IdleMinutes } from '../net/idle';
import { TerminalSection } from '../shell/places/settings/SelfSections';
import { DEFAULT_PREFS, setTerminalPrefs, terminalPrefs } from '../terminal/prefs';
import { themeStore } from '../themes/store';
import { setAgentLook } from '../themes/agentLook';
import { themeSync } from '../themes/sync';
import { AppearanceSettings } from './AppearanceSettings';
import { SETTINGS_REGISTER } from './register';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
const button = (label: string, scope: ParentNode = host) => [...scope.querySelectorAll<HTMLButtonElement>('button')]
  .find((item) => item.textContent === label);

beforeEach(() => {
  localStorage.clear();
  setLanguage('en');
  setTerminalPrefs(DEFAULT_PREFS);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  themeStore.setMode('system');
  themeStore.setShape({ corners: 'theme', room: 'theme' });
  setAgentLook('logo');
  themeSync.attach(undefined);
  themeSync.setEnabled(true);
  chooseLanguage('system');
});

describe('Settings defaults', () => {
  it('indexes each setting once and keeps Keyboard and the managed lists discoverable by section', () => {
    const { rows, sections } = SETTINGS_REGISTER;
    const ids = sections.map((section) => section.id);
    expect(new Set(rows.map((row) => row.id)).size).toBe(rows.length);
    expect(rows.every((row) => ids.includes(row.section))).toBe(true);
    expect(ids).toEqual(expect.arrayContaining(['keyboard', 'agents', 'shared', 'plugins', 'devices']));
    expect(rows.filter((row) => row.section === 'sign-in').map((row) => row.id)).toEqual(['idle-lock']);
  });

  it('resets a row alone, confirms the exact section changes, and preserves preferences outside the section', () => {
    setTerminalPrefs({ lineHeight: 1.2, copyOnSelect: true, readable: true, gpu: true });
    act(() => root.render(<TerminalSection />));
    expect(host.querySelectorAll('.settings-changed-dot')).toHaveLength(3);
    const lineReset = host.querySelector<HTMLButtonElement>('button[aria-label="Reset Row height to 1.0"]');
    expect(lineReset).not.toBeNull();
    act(() => lineReset?.click());
    expect(terminalPrefs()).toMatchObject({ lineHeight: 1, copyOnSelect: true, readable: true, gpu: true });
    act(() => button('Reset this section')?.click());
    let dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect([...dialog.querySelectorAll('li')].map((row) => row.textContent)).toEqual([
      'Copy what I select — Off',
      'Make hard-to-read colours readable — Off',
    ]);
    act(() => button('Keep my settings', dialog)?.click());
    expect(terminalPrefs().readable).toBe(true);
    act(() => button('Reset this section')?.click());
    dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    act(() => button('Reset settings', dialog)?.click());
    expect(terminalPrefs()).toEqual({ ...DEFAULT_PREFS, gpu: true });
    expect(JSON.parse(localStorage.getItem('agora.terminal.prefs') ?? '')).toEqual({ ...DEFAULT_PREFS, gpu: true });
    expect(button('Reset this section')).toBeUndefined();
  });

  it('keeps preferences that change while another reset is awaiting confirmation', () => {
    setTerminalPrefs({ lineHeight: 1.2 });
    act(() => root.render(<TerminalSection />));
    act(() => button('Reset this section')?.click());
    act(() => setTerminalPrefs({ scrollback: 10000 }));
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.querySelectorAll('li')).toHaveLength(1);
    expect(dialog.querySelector('li')?.textContent).toBe('Row height — 1.0');
    act(() => button('Reset settings', dialog)?.click());
    expect(terminalPrefs()).toMatchObject({ lineHeight: 1, scrollback: 10000 });
  });

  it('resets the language override and reconnects theme sync through the existing preference owner', async () => {
    themeSync.setEnabled(false);
    const ask = vi.fn(async () => ({ userSettings: { key: 'themes', value: new Uint8Array(), version: 0 } }));
    themeSync.attach(ask);
    chooseLanguage('en');
    const savedThemes = themeStore.syncSnapshot();
    act(() => root.render(<AppearanceSettings />));
    expect(localStorage.getItem('ui.language')).toBe('en');
    act(() => button(t('settings-reset-section'))?.click());
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.textContent).toContain(t('settings-reset-theme-sync'));
    expect(dialog.querySelectorAll('li')).toHaveLength(2);
    await act(async () => {
      button(t('settings-reset-confirm'), dialog)?.click();
      await themeSync.settled();
    });
    expect(localStorage.getItem('ui.language')).toBeNull();
    expect(themeSync.enabled()).toBe(true);
    expect(themeStore.syncSnapshot()).toEqual(savedThemes);
    expect(ask).toHaveBeenCalled();
  });

  it('shows changed dots and resets Corners and Room back to From the theme', () => {
    themeStore.setShape({ corners: 'sharp', room: 'compact' });
    act(() => root.render(<AppearanceSettings />));
    expect(host.querySelectorAll('.settings-changed-dot')).toHaveLength(2);
    act(() => button('Reset this section')?.click());
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect([...dialog.querySelectorAll('li')].map((row) => row.textContent)).toEqual([
      'Corners — From the theme',
      'Room — From the theme',
    ]);
    act(() => button('Reset settings', dialog)?.click());
    expect(themeStore.shape()).toMatchObject({ corners: 'theme', room: 'theme' });
    expect(host.querySelectorAll('.settings-changed-dot')).toHaveLength(0);
    expect(button('Reset this section')).toBeUndefined();
  });

  it('resets only the device idle timer in Sign-in and lock', () => {
    const onSet = vi.fn();
    function SignInSettings() {
      const [idle, setIdle] = useState<IdleMinutes>(10);
      return <ScreenPasswordSettings passwordSet onSet={onSet} idle={idle} onIdle={setIdle} />;
    }
    act(() => root.render(<SignInSettings />));
    act(() => button('Reset this section')?.click());
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect([...dialog.querySelectorAll('li')].map((row) => row.textContent)).toEqual(['Lock this window when idle — Never']);
    act(() => button('Reset settings', dialog)?.click());
    expect(host.querySelector('select')?.value).toBe('0');
    expect(button('Change password…')).toBeDefined();
    expect(onSet).not.toHaveBeenCalled();
  });
});
