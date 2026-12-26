import { afterEach, expect, it } from 'vitest';
import { languageReady, setLanguage } from '../i18n';
import { formatSize } from './files';
import { elapsedShort } from '../components/sessionChoice';
import { span } from './fleet';
import { duration, preciseDuration } from './time';
import { bytesLabel } from './view';

afterEach(() => setLanguage('en'));

it('formats fractional sizes and durations in the window language after switching', async () => {
  for (const language of ['en', 'tr', 'en']) {
    setLanguage(language);
    await languageReady();
    const labels = [bytesLabel(6 * 1024 ** 2), formatSize(1536), formatSize(12.5 * 1024 ** 2), preciseDuration(4100)];
    expect(labels).toEqual(language === 'tr'
      ? ['6,0 MB', '1,5 KB', '12,5 MB', '4,1 sn.']
      : ['6.0 MB', '1.5 KB', '12.5 MB', '4.1 s']);
  }
});

// t-15535: "4 min içinde sona erer": the marks of a running time stood in English in every language.
it('says how long something took in the window language, and in English with its short marks', async () => {
  const lengths = () => [duration(42_000), duration(65_000), duration(5_340_000), elapsedShort(2_040_000), span(40_000), span(240_000), span(7_500_000), span(7_200_000), span(3 * 86_400_000)];
  expect(lengths()).toEqual(['42 s', '1 min 5 s', '1 h 29 min', '34 min', '40 s', '4 min', '2 h 5 min', '2 h', '3 d']);
  setLanguage('tr');
  await languageReady();
  expect(lengths()).toEqual(['42 sn.', '1 dk. 5 sn.', '1 sa. 29 dk.', '34 dk.', '40 sn.', '4 dk.', '2 sa. 5 dk.', '2 sa.', '3 gün']);
});
