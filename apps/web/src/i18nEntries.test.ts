import { readFileSync } from 'node:fs';
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { runtimeLocale } from '../localeBuild';

// t-10982: the window parses a message when it is first shown, not all of English's at start (~32 ms of a cached first load at CPU
// x4). Each message must read exactly as the whole file parsed at once gives it, in English and in Turkish with English behind it.
async function fresh(navigatorLanguage = 'en-US') {
  vi.resetModules();
  vi.stubGlobal('navigator', { language: navigatorLanguage, languages: [navigatorLanguage] });
  return import('./i18n');
}

afterEach(() => {
  vi.doUnmock('@fluent/bundle');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const source = (lang: string) => runtimeLocale(readFileSync(`../../locales/${lang}/web.ftl`, 'utf8'));
function whole(lang: string): FluentBundle {
  const b = new FluentBundle(lang, { useIsolating: false });
  b.addResource(new FluentResource(source(lang)));
  return b;
}
// Every variable a message may name, so a placeable is filled, not shown as `{$x}`; numbers so plural selectors pick a variant.
const ARGS: Record<string, FluentVariable> = Object.fromEntries([...`${source('en')}${source('tr')}`.matchAll(/\$([a-zA-Z][\w-]*)/g)].map((m) => [m[1] as string, 2]));
const ids = (lang: string) => [...source(lang).matchAll(/^([a-zA-Z][\w-]*) *= */gm)].map((m) => m[1] as string);

describe('messages parsed when first shown', () => {
  it('read in English as the whole file parsed at once reads them', async () => {
    const i18n = await fresh('en-US');
    const en = whole('en');
    let n = 0;
    for (const id of new Set(ids('en'))) {
      const msg = en.getMessage(id);
      if (!msg?.value) continue;
      expect(i18n.t(id, ARGS), id).toBe(en.formatPattern(msg.value, ARGS, []));
      n += 1;
    }
    expect(n).toBeGreaterThan(5000);
  });

  it('read in Turkish as the whole files give them, English where Turkish has no message', async () => {
    const i18n = await fresh('tr-TR');
    await i18n.languageReady();
    expect(i18n.getLanguage()).toBe('tr');
    const tr = whole('tr');
    const en = whole('en');
    let n = 0;
    for (const id of new Set([...ids('tr'), ...ids('en')])) {
      const msg = tr.getMessage(id)?.value ? tr.getMessage(id) : en.getMessage(id);
      const from = tr.getMessage(id)?.value ? tr : en;
      if (!msg?.value) continue;
      expect(i18n.t(id, ARGS), id).toBe(from.formatPattern(msg.value, ARGS, []));
      n += 1;
    }
    expect(n).toBeGreaterThan(5000);
  });

  it('parse at start only what is shown, not the whole file', async () => {
    let parsed = 0;
    vi.doMock('@fluent/bundle', async (load) => {
      const real = await load<typeof import('@fluent/bundle')>();
      class Counted extends real.FluentResource {
        constructor(text: string) { parsed += text.length; super(text); }
      }
      return { ...real, FluentResource: Counted };
    });
    const i18n = await fresh('en-US');
    expect(i18n.t('app-name')).toBe('Agora');
    expect(i18n.t('home-title')).toBe('Home');
    expect(parsed).toBeLessThan(200);
  });
});
