import { readFileSync, readdirSync } from 'node:fs';
import { expect, it } from 'vitest';

// docs/ux/visual-language.md. Check clear signs of informal address in sentences, not compact action names.
// Turkish third-person forms such as “başlatılsın” also end in -sın, so checking that suffix alone is unsafe.
const informal = /(?:^|[^\p{L}])(?:sen|sana|seni|senden|senin|\p{L}+(?:bilirsin|emezsin|amazsın|malısın|melisin|yorsun|yorsan|[ıiuü]rs[ae]n))(?=$|[^\p{L}])/u;
function informalSentence(text: string): boolean {
  const words = text.replace(/\{[^}]*\}|`[^`]*`/g, ' ').toLocaleLowerCase('tr').match(/\p{L}+/gu) ?? [];
  return words.length > 1 && informal.test(words.join(' '));
}

it('keeps Turkish instructions and messages formal across clients', () => {
  expect(informalSentence('Bu notu kopyalayabilirsin.')).toBe(true);
  expect(informalSentence('Bir ajan seni bekliyor.')).toBe(true);
  expect(informalSentence('Bu notu kopyalayabilirsiniz.')).toBe(false);
  expect(informalSentence('Yeni ajan başlatılsın mı?')).toBe(false);
  expect(informalSentence('Kaydet')).toBe(false);

  const issues: string[] = [];
  const dir = '../../locales/tr';
  for (const file of readdirSync(dir).filter((name) => name.endsWith('.ftl'))) {
    const lines = readFileSync(`${dir}/${file}`, 'utf8').split('\n');
    lines.forEach((line, i) => {
      if (/^\s*#/.test(line)) return;
      const text = line.replace(/^(?:[\w-]+\s*=|\s*\*?\[[^\]]+\])\s*/, '');
      if (informalSentence(text)) issues.push(`${file}:${i + 1} ${text}`);
    });
  }
  expect(issues).toEqual([]);
});
