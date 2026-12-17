import { afterEach, expect, it } from 'vitest';
import { languageReady, setLanguage } from '../i18n';
import { formatSize } from './files';
import { preciseDuration } from './time';
import { bytesLabel } from './view';

afterEach(() => setLanguage('en'));

it('formats fractional sizes and durations in the window language after switching', async () => {
  for (const language of ['en', 'tr', 'en']) {
    setLanguage(language);
    await languageReady();
    const labels = [bytesLabel(6 * 1024 ** 2), formatSize(1536), formatSize(12.5 * 1024 ** 2), preciseDuration(4100)];
    expect(labels).toEqual(language === 'tr'
      ? ['6,0 MB', '1,5 KB', '12,5 MB', '4,1 s']
      : ['6.0 MB', '1.5 KB', '12.5 MB', '4.1 s']);
  }
});
