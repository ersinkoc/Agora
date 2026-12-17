// Fluent messages from the shared locales/ directory (ADR-0007). All user-facing text comes from here.
// The user's language first, English behind it: a message missing from a translation shows in English, not as a key.
// English is the source and the fallback, so it is in the window's first chunk. Every other language is its own chunk, loaded only
// when it is chosen (t-6517): main.tsx waits for `languageReady()` before the first paint, so a Turkish window never shows English
// first. A language chosen later is drawn once its chunk is in; until then the window keeps its language.
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import webEn from '../../../locales/en/web.ftl?raw';
import { warmFontFor } from './design/fontWarm';

const LOADERS: Record<string, () => Promise<string>> = {
  tr: () => import('../../../locales/tr/web.ftl?raw').then((m) => m.default),
};
const SOURCES: Record<string, string> = { en: webEn };
const loading = new Map<string, Promise<void>>();

/** Loads a language's messages once. A chunk that cannot be loaded (the page is offline, or a new version replaced it) leaves that
 *  language unloaded, so the window stays in English; it is tried again at the next choice. */
export function loadLanguage(lang: string): Promise<void> {
  const load = LOADERS[lang];
  if (lang in SOURCES || !load) return Promise.resolve();
  let pending = loading.get(lang);
  if (!pending) {
    pending = load().then((text) => { SOURCES[lang] = text; }, (error: unknown) => {
      console.error('could not load the language', lang, error);
      loading.delete(lang);
    });
    loading.set(lang, pending);
  }
  return pending;
}

const bundles = new Map<string, FluentBundle>();

/** A language's bundle, parsed once; only called for a language whose messages are loaded. */
function bundle(lang: string): FluentBundle {
  let b = bundles.get(lang);
  if (!b) {
    b = new FluentBundle(lang, { useIsolating: false });
    // `SOURCES.en`, not `webEn` again: the minifier writes a string constant out at every use, and a second use put English's
    // 302 kB in the chunk twice (check-web-size.mjs now fails on that).
    const errors = b.addResource(new FluentResource(SOURCES[lang] ?? SOURCES.en ?? ''));
    if (errors.length > 0) console.error('locale errors', lang, errors);
    bundles.set(lang, b);
  }
  return b;
}

// `tr-TR` -> `tr`; anything without a translation is English.
export function pickLanguage(tag: string | undefined): string {
  const primary = (tag ?? 'en').split(/[-_.@]/)[0]?.toLowerCase() ?? 'en';
  return primary === 'en' || primary in LOADERS ? primary : 'en';
}

// Languages written right to left. The page's direction follows the language so a right-to-left translation lays out correctly
// from its first release (docs/architecture.md: RTL is fully supported in the web client).
const RTL = new Set(['ar', 'he', 'fa', 'ur', 'ps', 'sd', 'yi', 'dv', 'ku']);

export function directionOf(lang: string): 'rtl' | 'ltr' {
  return RTL.has(lang.split(/[-_]/)[0]?.toLowerCase() ?? '') ? 'rtl' : 'ltr';
}

export type LanguagePreference = 'system' | 'en' | 'tr';
const PREFERENCE_KEY = 'ui.language';
const listeners = new Set<() => void>();
// English until the language asked for is loaded, so a message is never shown as its id.
let chain: FluentBundle[] = [bundle('en')];
let language = 'en';
/** The language last asked for, and the promise that draws it: `languageReady` resolves once the window speaks it (or English, if
 *  its messages could not be loaded). */
let wanted = 'en';
let ready: Promise<void> = Promise.resolve();

function readPreference(): LanguagePreference {
  try {
    const saved = localStorage.getItem(PREFERENCE_KEY);
    if (saved === 'en' || saved === 'tr') return saved;
  } catch { /* Storage can be unavailable; the browser language remains a useful default. */ }
  return 'system';
}

let preference = readPreference();
const browserLanguage = () => typeof navigator !== 'undefined' ? navigator.language : 'en';

export const getLanguage = () => language;
export const getLanguagePreference = () => preference;
export function subscribeLanguage(listener: () => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export const languageReady = (): Promise<void> => ready;

export function setLanguage(tag: string | undefined): void {
  const lang = pickLanguage(tag);
  warmFontFor(lang);
  wanted = lang;
  if (lang in SOURCES) {
    ready = Promise.resolve();
    apply(lang);
    return;
  }
  ready = loadLanguage(lang).then(() => {
    if (wanted === lang) apply(lang in SOURCES ? lang : 'en');
  });
}

function apply(lang: string): void {
  chain = lang === 'en' ? [bundle('en')] : [bundle(lang), bundle('en')];
  language = lang;
  if (typeof document !== 'undefined') {
    document.documentElement.lang = lang;
    document.documentElement.dir = directionOf(lang);
  }
  for (const listener of listeners) listener();
}

// Only an explicit choice writes a browser preference. Changing it never replaces application/session state.
export function chooseLanguage(value: LanguagePreference): boolean {
  preference = value;
  let saved = true;
  try {
    if (value === 'system') localStorage.removeItem(PREFERENCE_KEY);
    else localStorage.setItem(PREFERENCE_KEY, value);
  } catch { saved = false; }
  setLanguage(value === 'system' ? browserLanguage() : value);
  return saved;
}

setLanguage(preference === 'system' ? browserLanguage() : preference);
if (typeof window !== 'undefined') {
  window.addEventListener('languagechange', () => {
    if (preference === 'system') setLanguage(browserLanguage());
  });
  window.addEventListener('storage', (event) => {
    if (event.key === PREFERENCE_KEY || event.key === null) {
      preference = readPreference();
      setLanguage(preference === 'system' ? browserLanguage() : preference);
    }
  });
}

export function t(id: string, args?: Record<string, FluentVariable>, errors?: Error[]): string {
  for (const b of chain) {
    const msg = b.getMessage(id);
    if (msg?.value) return b.formatPattern(msg.value, args, errors);
  }
  return id; // a missing key is visible in the UI and caught by the test
}

// Keep one decimal even for whole values, without grouping digits in compact size and duration labels.
const decimals = new Map<string, Intl.NumberFormat>();
export function oneDecimal(value: number): string {
  let format = decimals.get(language);
  if (!format) {
    format = new Intl.NumberFormat(language, { minimumFractionDigits: 1, maximumFractionDigits: 1, useGrouping: false });
    decimals.set(language, format);
  }
  return format.format(value);
}
