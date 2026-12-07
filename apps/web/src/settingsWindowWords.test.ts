// t-3977 (agent-191, from mac/agent-67's WKWebView check): what Settings keeps per window says "this window", not "this browser",
// so the desktop app reads right too; a device's trust keeps "browser" where it means the browser's own key.
import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from './i18n';

const PER_WINDOW = ['idle-lock-hint', 'idle-lock-hint-no-password', 'keys-desc', 'keys-unreadable', 'keys-reset-body', 'theme-import-hint',
  'theme-sync-off', 'theme-sync-local', 'theme-sync-older', 'theme-sync-too-large', 'theme-sync-newer', 'layout-panel-plugin-missing'];

afterEach(() => setLanguage('en'));

describe('Settings\' words for what a window keeps (t-3977)', () => {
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
