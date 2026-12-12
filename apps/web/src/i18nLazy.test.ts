import { afterEach, describe, expect, it, vi } from 'vitest';

// Only English is in the window's first chunk; another language loads when it is chosen (t-6517). Each test imports a fresh i18n
// module, so Turkish is not loaded yet (testSetup.ts loads it into the shared one).
async function fresh(navigatorLanguage = 'en-US') {
  vi.resetModules();
  vi.stubGlobal('navigator', { language: navigatorLanguage, languages: [navigatorLanguage] });
  return import('./i18n');
}

afterEach(() => {
  vi.doUnmock('../../../locales/tr/web.ftl?raw');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('a language other than English', () => {
  it('shows English, never message ids, until its messages are in, then switches once', async () => {
    const i18n = await fresh('tr-TR');
    expect(i18n.getLanguage()).toBe('en');
    expect(i18n.t('state-needs-you')).toBe('Needs you');
    const heard = vi.fn();
    i18n.subscribeLanguage(heard);
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
    expect(i18n.t('state-needs-you')).toBe('Sizi bekliyor');
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it('keeps the later choice when an earlier one finishes loading after it', async () => {
    const i18n = await fresh();
    i18n.setLanguage('tr');
    i18n.setLanguage('en');
    await i18n.loadLanguage('tr');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('en');
    expect(i18n.t('state-needs-you')).toBe('Needs you');
    i18n.setLanguage('tr'); // loaded now: synchronous
    expect(i18n.getLanguage()).toBe('tr');
  });

  it('stays in English when its messages cannot be loaded, and tries again at the next choice', async () => {
    vi.doMock('../../../locales/tr/web.ftl?raw', () => { throw new Error('offline'); });
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const i18n = await fresh('tr-TR');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('en');
    expect(i18n.t('state-needs-you')).toBe('Needs you');
    expect(errors).toHaveBeenCalled();
    vi.doUnmock('../../../locales/tr/web.ftl?raw');
    i18n.setLanguage('tr');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
  });

  it('is not in the first chunk: i18n.ts imports only English statically', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync('src/i18n.ts', 'utf8');
    expect([...source.matchAll(/^import .*\.ftl\?raw';$/gm)].map((m) => m[0])).toEqual(["import webEn from '../../../locales/en/web.ftl?raw';"]);
  });
});
