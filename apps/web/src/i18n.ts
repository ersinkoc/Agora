// Fluent messages from the shared locales/ directory (ADR-0007). All user-facing text comes from here.
// The user's language first, English behind it: a message missing from a translation shows in English, not as a key.
// English is the source and the fallback, so it is in the window's first chunk. Every other language is its own chunk, loaded only
// when it is chosen (t-6517): main.tsx waits for `languageReady()` before the first paint, so a Turkish window never shows English
// first. A language chosen later is drawn once its chunk is in; until then the window keeps its language.
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import webEn from '../../../locales/en/web.ftl?raw';
import { warmFontFor } from './design/fontWarm';

// A language's chunk brings its window words and its shared error words (errors.ftl, read by net/errorText.ts), so neither is in the
// window of a person who reads another language (t-12050).
const LOADERS: Record<string, () => Promise<{ web: string; errors: string }>> = {
  tr: () => import('./localeTr').then((m) => m.tr),
};
const SOURCES: Record<string, string> = { en: webEn };
const ERROR_SOURCES: Record<string, string> = {};

// A rarely opened card's own words (t-15510): its chunk hands them over with `addWords`, so neither the sign-in nor the window carries
// them. They follow the language's web.ftl in its bundle; a key web.ftl also has keeps web.ftl's words (a test forbids the overlap).
const EXTRA: Record<string, string[]> = {};
const extraOf = (lang: string): string => (EXTRA[lang] ?? []).map((s) => `\n${s}`).join('');

/** Adds a card's own words for `lang` (a Fluent source), once: the same source again changes nothing. Called by the card's chunk before
 *  it draws; a language loaded later takes them too. */
export function addWords(lang: string, source: string): void {
  const list = (EXTRA[lang] ??= []);
  if (list.includes(source)) return;
  list.push(source);
  const b = bundles.get(lang);
  if (b) { b.source += `\n${source}`; b.index = undefined; }
}

/** A loaded language's shared error words (errors.ftl); undefined for English (net/errorText.ts has it) or one not loaded yet. */
export const errorSource = (lang: string): string | undefined => ERROR_SOURCES[lang];
const loading = new Map<string, Promise<void>>();

/** Loads a language's messages once. A chunk that cannot be loaded (the page is offline, or a new version replaced it) leaves that
 *  language unloaded, so the window stays in English; it is tried again at the next choice. */
export function loadLanguage(lang: string): Promise<void> {
  const load = LOADERS[lang];
  if (lang in SOURCES || !load) return Promise.resolve();
  let pending = loading.get(lang);
  if (!pending) {
    pending = load().then(({ web, errors }) => { ERROR_SOURCES[lang] = errors; SOURCES[lang] = web; }).catch((error: unknown) => {
      console.error('could not load the language', lang, error);
      loading.delete(lang);
    });
    loading.set(lang, pending);
  }
  return pending;
}

// A language's messages are parsed one at a time, when first asked for (t-10969/t-10982): parsing all of English's 5,304 at start took
// ~32 ms of a cached first load at CPU x4. At first use the source is indexed with the regex Fluent's own resource reader splits it
// by (one pass, no parsing): an entry runs from its `id =` at the start of a line to the next one, so a slice parses to exactly the
// entry the whole file would give. The first of two entries with one id wins, as a bundle does without overrides.
const RE_ENTRY_START = /^(-?[a-zA-Z][\w-]*) *= */gm;
interface Lazy { bundle: FluentBundle; source: string; index?: Map<string, [number, number]>; read: Set<string> }
const bundles = new Map<string, Lazy>();

/** A language's bundle, nothing parsed yet; only called for a language whose messages are loaded. */
function bundle(lang: string): Lazy {
  let b = bundles.get(lang);
  if (!b) {
    // `SOURCES.en`, not `webEn` again: the minifier writes a string constant out at every use, and a second use put English's
    // 302 kB in the chunk twice (check-web-size.mjs now fails on that).
    b = { bundle: new FluentBundle(lang, { useIsolating: false }), source: (SOURCES[lang] ?? SOURCES.en ?? '') + extraOf(lang), read: new Set() };
    bundles.set(lang, b);
  }
  return b;
}

function indexOf(b: Lazy): Map<string, [number, number]> {
  if (b.index) return b.index;
  const starts: [string, number][] = [];
  const re = new RegExp(RE_ENTRY_START.source, 'gm');
  for (let m = re.exec(b.source); m; m = re.exec(b.source)) starts.push([m[1] as string, m.index]);
  const index = new Map<string, [number, number]>();
  starts.forEach(([id, start], i) => { if (!index.has(id)) index.set(id, [start, starts[i + 1]?.[1] ?? b.source.length]); });
  return (b.index = index);
}

/** Parses the entry `id` (a message, or a term with its `-`) into the bundle once, with every message and term it refers to. */
function read(b: Lazy, id: string): void {
  if (b.read.has(id)) return;
  const at = indexOf(b).get(id);
  // Not marked when missing: a card's words may come later (`addWords`).
  if (!at) return;
  b.read.add(id);
  const resource = new FluentResource(b.source.slice(at[0], at[1]));
  const errors = b.bundle.addResource(resource);
  if (errors.length > 0) console.error('locale errors', b.bundle.locales[0], errors);
  const refs: string[] = [];
  refsIn(resource.body, refs);
  for (const ref of refs) read(b, ref);
}

// The messages (`{ other-id }`) and terms (`{ -term }`) a parsed entry refers to: Fluent resolves them in the same bundle when it formats.
function refsIn(node: unknown, out: string[]): void {
  if (Array.isArray(node)) { for (const n of node) refsIn(n, out); return; }
  if (!node || typeof node !== 'object') return;
  const n = node as { type?: unknown; name?: unknown };
  if (n.type === 'mesg' && typeof n.name === 'string') out.push(n.name);
  if (n.type === 'term' && typeof n.name === 'string') out.push(`-${n.name}`);
  for (const v of Object.values(node)) if (v && typeof v === 'object') refsIn(v, out);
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
let chain: Lazy[] = [bundle('en')];
let language = 'en';
/** The language last asked for, and the promise that draws it: `languageReady` resolves once the window speaks it (or English, if
 *  its messages could not be loaded). */
let wanted = 'en';
let ready: Promise<void> = Promise.resolve();
let missed = false;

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

export function languageReady(): Promise<void> {
  // Its messages did not come (the network was away): whoever waits for them again asks for them again (t-19524).
  if (missed) setLanguage(wanted);
  return ready;
}

export function setLanguage(tag: string | undefined): void {
  const lang = pickLanguage(tag);
  warmFontFor(lang);
  wanted = lang;
  missed = false;
  if (lang in SOURCES) {
    ready = Promise.resolve();
    apply(lang);
    return;
  }
  ready = loadLanguage(lang).then(() => {
    if (wanted !== lang) return;
    missed = !(lang in SOURCES);
    apply(missed ? 'en' : lang);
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
    read(b, id);
    const msg = b.bundle.getMessage(id);
    if (msg?.value) return b.bundle.formatPattern(msg.value, args, errors);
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
