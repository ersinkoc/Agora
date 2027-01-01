// Runs before every test file (vite.config.ts, `test.setupFiles`). English is the source locale and what the tests are written in, as on
// CI. Node takes both of these from the machine's language (a Turkish Windows says "tr-TR"):
// - `navigator.language`, which `i18n.ts` reads once when it loads, so the window would be drawn in another language;
// - the default locale of `Intl` number formats, so a count a component formats with no locale ("78.3K") would read "78,3B".
// A test that is about the language stubs `navigator` itself, and a format given its own locale keeps it.
if (typeof navigator !== 'undefined' && !navigator.language.startsWith('en')) {
  Object.defineProperty(globalThis.navigator, 'language', { value: 'en-US', configurable: true });
  Object.defineProperty(globalThis.navigator, 'languages', { value: ['en-US', 'en'], configurable: true });
}
if (!new Intl.NumberFormat().resolvedOptions().locale.startsWith('en')) {
  const Base = Intl.NumberFormat;
  const English = function NumberFormat(this: unknown, locales?: string | string[], options?: Intl.NumberFormatOptions) {
    return new Base(locales ?? 'en-US', options);
  } as unknown as typeof Intl.NumberFormat;
  Object.defineProperty(English, 'prototype', { value: Base.prototype });
  Object.defineProperty(English, 'supportedLocalesOf', { value: Base.supportedLocalesOf.bind(Base) });
  Object.defineProperty(Intl, 'NumberFormat', { value: English, configurable: true, writable: true });
}
// Turkish is its own chunk in the window, loaded before the first paint (t-6517). Tests switch to it synchronously with
// `setLanguage('tr')`, so it is loaded here, before any test runs. A dynamic import, after the navigator override above: a static
// one would be hoisted above it and i18n would start in the machine's language.
const { loadLanguage } = await import('./i18n');
await loadLanguage('tr');
// So are the words a later part brings itself: a test draws one piece of a page without the page. That each part of the window really
// brings them is partWords.test.ts's to say.
await Promise.all([import('./components/reachProxyWords'), import('./office/officeWords'), import('./pages/deviceWords'), import('./components/agentChoiceWords'), import('./pages/auditWords'), import('./flows/setupWords'), import('./components/cardDesignWords')]);

export {};
