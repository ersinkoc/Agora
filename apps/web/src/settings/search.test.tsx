// @vitest-environment jsdom
import { act, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { CommandPalette } from '../components/CommandPalette';
import { setLanguage, t } from '../i18n';
import { FindSettings, revealSetting, useSettingsReveal } from './FindSettings';
import { findSettings, settingsPaletteEntries, settingsSearchEntries, settingsSelection } from './search';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const reach = { hub: true, agents: true, shared: true };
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
  vi.useRealTimers();
});

function type(input: HTMLInputElement, text: string) {
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}
function key(target: EventTarget, name: string, extra: KeyboardEventInit = {}) {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name, ...extra });
  act(() => { target.dispatchEvent(event); });
  return event;
}

describe('Settings search', () => {
  it('finds labels, descriptions and aliases in the window’s language', () => {
    const entries = settingsSearchEntries({ reach });
    expect(findSettings(entries, 'scrollback').map((entry) => entry.row)).toContain('terminal-history');
    expect(findSettings(entries, 'memory per pane').map((entry) => entry.row)).toContain('terminal-history');
    expect(findSettings(entries, 'colour scheme')[0]?.row).toBe('color-scheme');
    expect(findSettings(entries, 'language').map((entry) => entry.row)).toEqual(['language']);
    expect(findSettings(entries, 'terminal history').map((entry) => entry.row)).toContain('terminal-history');
    expect(findSettings(entries, '    ')).toEqual([]);
    setLanguage('tr');
    expect(findSettings(settingsSearchEntries({ reach }), 'KAYDIRMA GEÇMİŞİ')[0]?.row).toBe('terminal-history');
  });

  it('finds the places bar\'s names only in a window wide enough to draw the bar (the phone\'s frame has none)', () => {
    expect(settingsSearchEntries({ reach }).some((entry) => entry.row === 'place-names')).toBe(true);
    expect(settingsSearchEntries({ reach, phone: true }).some((entry) => entry.row === 'place-names')).toBe(false);
    expect(settingsSearchEntries({ reach, phone: true }).some((entry) => entry.row === 'color-scheme')).toBe(true);
  });
  it('keeps unavailable sections and remote destinations out of offline search', () => {
    const entries = settingsSearchEntries({ reach: { hub: false, agents: false, shared: false } });
    expect(entries.some((entry) => entry.place || ['audit', 'sign-in', 'devices', 'agents', 'shared'].includes(entry.section))).toBe(false);
  });

  it.each([['en', 'account', 'update'], ['tr', 'hesap', 'güncelleme']])('finds accounts and machine updates in %s', (lang, accounts, updates) => {
    setLanguage(lang);
    const entries = settingsSearchEntries({ reach });
    expect(findSettings(entries, accounts).some((entry) => entry.place === 'usage')).toBe(true);
    expect(findSettings(entries, updates).some((entry) => entry.place === 'machines')).toBe(true);
  });

  it.each(['en', 'tr'])('opens every %s search result at the same destination from the palette', (language) => {
    setLanguage(language);
    const entries = settingsSearchEntries({ reach });
    const go = vi.fn<(path: string) => void>();
    const palette = settingsPaletteEntries({ reach }, go);
    expect(palette).toHaveLength(entries.length);
    expect(new Set(palette.map((item) => item.id)).size).toBe(entries.length);
    for (const entry of entries) {
      const item = palette.find((candidate) => candidate.id === `settings-${entry.row ?? entry.anchor}`);
      expect(item?.searchText).toBe(entry.words);
      go.mockClear();
      item?.run();
      expect(go).toHaveBeenCalledOnce();
      const path = go.mock.calls[0]?.[0];
      expect(settingsSelection(path)).toEqual(entry.place
        ? { place: entry.place }
        : { section: entry.section, row: entry.row });
    }
  });

  it('keeps the project Flow link when agent kinds are unavailable and hides it without a hub', () => {
    const scope = { reach: { ...reach, agents: false } };
    const go = vi.fn();
    const flows = settingsPaletteEntries(scope, go).find((item) => item.id === 'settings-flows');
    flows?.run();
    expect(go).toHaveBeenCalledWith('flows');
    const offline = { reach: { ...reach, hub: false } };
    expect(settingsSearchEntries(offline).some((entry) => entry.anchor === 'flows')).toBe(false);
    expect(settingsPaletteEntries(offline, go).some((item) => item.id === 'settings-flows')).toBe(false);
  });

  it('accepts known rows under existing anchors and falls back for malformed or mismatched paths', () => {
    expect(settingsSelection('lock/idle-lock')).toEqual({ section: 'sign-in', row: 'idle-lock' });
    expect(settingsSelection('terminal/language')).toEqual({ section: 'terminal' });
    expect(settingsSelection('appearance/language//extra')).toEqual({ section: 'appearance' });
    expect(settingsSelection('devices/%')).toEqual({ section: 'devices' });
    expect(settingsSelection('passkeys')).toEqual({ section: 'sign-in' });
    expect(settingsSelection('machines')).toEqual({ place: 'machines' });
    expect(settingsSelection('flows')).toEqual({ place: 'board' });
    expect(settingsSelection('accounts')).toEqual({ place: 'usage' });
    expect(settingsSelection('updates')).toEqual({ place: 'machines' });
    expect(settingsSelection('appearance/editor')).toEqual({ section: 'appearance', row: 'editor' });
    expect(settingsSelection('plugins/catalog')).toEqual({ section: 'plugins', row: 'catalog' });
    expect(settingsSelection('terminal/catalog')).toEqual({ section: 'terminal' });
  });

  it('indexes Flows in Settings search in English and Turkish and points to Board (t-6971)', () => {
    const en = findSettings(settingsSearchEntries({ reach }), 'flow');
    expect(en.some((entry) => entry.anchor === 'flows' && entry.place === 'board')).toBe(true);
    setLanguage('tr');
    const tr = findSettings(settingsSearchEntries({ reach }), 'akış');
    expect(tr.some((entry) => entry.anchor === 'flows' && entry.place === 'board')).toBe(true);
  });

  it('focuses Find only while Settings is present and navigates to a result with Enter', () => {
    const onChoose = vi.fn();
    act(() => root.render(<FindSettings entries={settingsSearchEntries({ reach })} onChoose={onChoose}><nav>Sections</nav></FindSettings>));
    const input = host.querySelector('input')!;
    expect(key(document.body, 'f', { ctrlKey: true }).defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(input);
    type(input, 'scrollback');
    expect(host.querySelector('h3')?.textContent).toBe('Terminal');
    expect(host.textContent).toContain(t('terminal-history'));
    key(input, 'Enter');
    expect(onChoose).toHaveBeenCalledWith(expect.objectContaining({ row: 'terminal-history', section: 'terminal' }));
    expect(host.textContent).toContain('Sections');
    const dialog = document.createElement('div');
    dialog.setAttribute('role', 'dialog');
    host.append(dialog);
    expect(key(document.body, 'f', { ctrlKey: true }).defaultPrevented).toBe(false);
    dialog.remove();
    act(() => root.render(null));
    expect(key(document.body, 'f', { ctrlKey: true }).defaultPrevented).toBe(false);
  });

  it('finds the same alias in the palette but keeps Settings results out of the empty query', () => {
    const go = vi.fn();
    act(() => root.render(<CommandPalette items={[
      { id: 'existing', label: 'Existing command', run: () => {} }, ...settingsPaletteEntries({ reach }, go),
    ]} onClose={() => {}} />));
    const input = document.querySelector<HTMLInputElement>('.palette__input')!;
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(1);
    type(input, 'scrollback');
    const result = document.getElementById('palette-settings-terminal-history')!;
    expect(result.textContent).toContain('Settings: Lines of history kept');
    act(() => result.click());
    expect(go).toHaveBeenCalledWith('terminal/terminal-history');
  });

  it('reveals a linked row when the deferred section replaces its loading shape', async () => {
    function Section({ ready }: { ready: boolean }) {
      const region = useRef<HTMLDivElement>(null);
      useSettingsReveal(region, 'language');
      return <div ref={region} tabIndex={-1}>
        {ready ? <div className="kit-setting"><span data-setting-row="language" /><button /></div> : <div data-loading="pane" />}
      </div>;
    }
    act(() => root.render(<Section ready={false} />));
    await act(async () => root.render(<Section ready />));
    expect(host.querySelector('[data-setting-revealed]')).not.toBeNull();
    expect(document.activeElement).toBe(host.querySelector('button'));
  });

  it('marks and focuses a rendered row, then removes the mark', () => {
    vi.useFakeTimers();
    host.innerHTML = '<div class="kit-setting"><span data-setting-row="language">Language</span><select><option>English</option></select></div>';
    const row = host.querySelector<HTMLElement>('.kit-setting')!;
    expect(revealSetting(host, 'not-a-row')).toBe(false);
    expect(revealSetting(host, 'language')).toBe(true);
    expect(row.hasAttribute('data-setting-revealed')).toBe(true);
    expect(document.activeElement).toBe(row.querySelector('select'));
    vi.advanceTimersByTime(1800);
    expect(row.hasAttribute('data-setting-revealed')).toBe(false);
  });
});
