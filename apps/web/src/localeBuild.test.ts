import { FluentBundle, FluentResource } from '@fluent/bundle';
import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { SHARED_ID_FILES, localeModule, runtimeLocale } from '../localeBuild';

const moduleURL = (code: string) => 'data:text/javascript;base64,' + Buffer.from(code).toString('base64');
const load = async (url: string): Promise<string> => (await import(/* @vite-ignore */ url)).default;

it.each([...SHARED_ID_FILES])('preserves every parsed and formatted %s message in both languages', async (file) => {
  const source = (lang: string) => readFileSync(`../../locales/${lang}/${file}.ftl`, 'utf8');
  const english = { source: source('en'), path: moduleURL(localeModule(source('en'))) };
  for (const lang of ['en', 'tr']) {
    const original = source(lang);
    const built = await load(lang === 'en' ? english.path : moduleURL(localeModule(original, english)));
    expect(built.split('\n')[0]).toBe(original.split(/\r?\n/)[0]);
    const bundle = (text: string) => {
      const b = new FluentBundle(lang, { useIsolating: false });
      // Card messages can reference the window vocabulary (e.g. machine-flow-title).
      if (file === 'flow-setup') expect(b.addResource(new FluentResource(readFileSync(`../../locales/${lang}/web.ftl`, 'utf8')))).toEqual([]);
      expect(b.addResource(new FluentResource(text))).toEqual([]);
      return b;
    };
    const before = bundle(original), after = bundle(built);
    const args = Object.fromEntries([...original.matchAll(/\$([a-zA-Z][\w-]*)/g)].map(m => [m[1], 2]));
    const entries = (text: string) => Object.fromEntries(new FluentResource(text).body.map(m => [m.id, m]));
    expect(entries(built)).toEqual(entries(original));
    for (const { id, value } of new FluentResource(original).body) {
      if (!value || id.startsWith('-')) continue;
      expect(after.formatPattern(after.getMessage(id)!.value!, args), id).toBe(before.formatPattern(value, args));
    }
  }
});

it('keeps translations with missing keys independent for per-message fallback', async () => {
  const en = 'first = One\nsecond = Two';
  const tr = 'second = İki';
  expect(await load(moduleURL(localeModule(tr, { source: en, path: 'unused' })))).toBe(tr);
});

it('keeps the locale header and literal hashes in multiline messages', () => {
  expect(runtimeLocale('# header\r\n## note\r\nid = #value\r\n    #more')).toBe('# header\r\n\r\nid = #value\r\n    #more');
});

it('matches translated values by id across reordered CRLF files', async () => {
  const source = 'first = One\r\nsecond = Two';
  const tr = 'second = İki\r\nfirst = Bir';
  const path = moduleURL(localeModule(source));
  expect(await load(moduleURL(localeModule(tr, { source, path })))).toBe('first = Bir\nsecond = İki');
});
