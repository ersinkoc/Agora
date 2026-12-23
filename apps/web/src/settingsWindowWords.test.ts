// t-3977 (agent-191, from mac/agent-67's WKWebView check): what Settings keeps per window says "this window", not "this browser",
// so the desktop app reads right too; a device's trust keeps "browser" where it means the browser's own key.
import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from './i18n';

const PER_WINDOW = ['idle-lock-hint', 'idle-lock-hint-no-password', 'keys-desc', 'keys-unreadable', 'keys-reset-body', 'theme-import-hint',
  'theme-sync-off', 'theme-sync-local', 'theme-sync-older', 'theme-sync-too-large', 'theme-sync-newer', 'layout-panel-plugin-missing',
  // t-13635: the sections' own lines say it the same way.
  'attention-settings-desc', 'sounds-desc', 'shell-settings-terminal-line', 'shell-settings-advanced-line', 'shell-settings-notifications-line',
  'settings-file-hint', 'plugins-intro', 'plugin-replaces-hub', 'plugin-replaced', 'shell-settings-plugins-none'];

afterEach(() => setLanguage('en'));

describe('Settings\' words for what a window keeps (t-3977)', () => {
  // t-13635 row 8: the settings file says what it leaves out, and where that has its own file.
  it('the settings file names the Keyboard section, whose shortcuts it leaves out', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      expect(t('settings-file-hint'), lang).toContain(t('shell-settings-keyboard'));
    }
  });
  // t-13635 row 1: the idle lock is kept for every window of this browser or app, so its words say "this window", not "only" this one.
  it('never say "only" for the idle lock', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const key of ['idle-lock-hint', 'idle-lock-hint-no-password']) expect(t(key), `${lang} ${key}`).not.toMatch(/\bonly\b|yalnızca/i);
    }
  });

  it('say "this window" in English and Turkish, never "this browser"', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const key of [...PER_WINDOW, 'device-appearance-intro']) {
        const text = t(key, { name: 'Light', max: 512 });
        expect(text, `${lang} ${key}`).not.toMatch(/browser|tarayıcı/i);
        expect(text, `${lang} ${key}`).toMatch(/window|pencere/i);
      }
    }
  });
});
