import { afterEach, describe, expect, it, vi } from 'vitest';

// Only English is in the window's first chunk; another language loads when it is chosen (t-6517). Each test imports a fresh i18n
// module, so Turkish is not loaded yet (testSetup.ts loads it into the shared one).
async function fresh(navigatorLanguage = 'en-US') {
  vi.resetModules();
  vi.stubGlobal('navigator', { language: navigatorLanguage, languages: [navigatorLanguage] });
  return import('./i18n');
}

afterEach(() => {
  vi.doUnmock('./localeTr');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('a language other than English', () => {
  it('says a shared error in English until the language chunk is in, then in it (t-12050: errors.ftl comes with it)', async () => {
    // The chunk comes only when the test lets it, so the words before it are read while it is on its way.
    const actual = await vi.importActual<typeof import('./localeTr')>('./localeTr');
    let arrive = () => {};
    const arrived = new Promise<void>((resolve) => { arrive = resolve; });
    vi.doMock('./localeTr', async () => { await arrived; return actual; });
    const i18n = await fresh('tr-TR');
    const { errorText } = await import('./net/errorText');
    expect(i18n.getLanguage()).toBe('en');
    expect(errorText('job.unknown')).toBe('This job cannot be reached from here: it has ended, there is none with this ID, or it belongs to another agent. Check the list of jobs.');
    arrive();
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
    expect(errorText('job.unknown')).toBe('Bu işe buradan ulaşılamıyor: iş bitmiş, bu kimlikle bir iş yok ya da iş başka bir ajana ait. İş listesini kontrol edin.');
  });

  it('shows English, never message ids, until its messages are in, then switches once', async () => {
    const i18n = await fresh('tr-TR');
    expect(i18n.getLanguage()).toBe('en');
    expect(i18n.t('state-needs-you')).toBe('Needs you');
    const heard = vi.fn();
    i18n.subscribeLanguage(heard);
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
    expect(i18n.t('state-needs-you')).toBe('Sizi bekliyor');
    expect(i18n.t('terminal-past')).toBe('Terminal geçmişi');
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
    vi.doMock('./localeTr', () => { throw new Error('offline'); });
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const i18n = await fresh('tr-TR');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('en');
    expect(i18n.t('state-needs-you')).toBe('Needs you');
    expect(errors).toHaveBeenCalled();
    vi.doUnmock('./localeTr');
    i18n.setLanguage('tr');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
  });

  it('asks for messages that did not come again when they are waited for again (t-19524)', async () => {
    vi.doMock('./localeTr', () => { throw new Error('offline'); });
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const i18n = await fresh('tr-TR');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('en');
    vi.doUnmock('./localeTr');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
  });

  // WebKit gives a chunk whose loading was cut off (a reload in the middle of it) as an empty module instead of refusing it.
  it('takes a chunk that comes empty as one that cannot be loaded', async () => {
    vi.doMock('./localeTr', () => ({ tr: undefined }));
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const i18n = await fresh('tr-TR');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('en');
    expect(errors).toHaveBeenCalled();
    vi.doUnmock('./localeTr');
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
