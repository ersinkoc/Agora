// The saved light or dark, set before the first paint (t-12496): the main script sets the theme a frame or two later, so a window whose
// saved scheme is not the system's flashed the system's colours at every load. vite.config.ts puts this file before the styles as a
// classic script of its own (the page policy allows no inline one). It says the scheme only; themes/store.ts still decides everything,
// and themeFirst.test.ts holds the two to the same key and values. Safe mode reads nothing stored.
(function () {
  try {
    if (new URLSearchParams(location.search).has('safe')) return;
    var mode = window.localStorage.getItem('agora.theme');
    if (mode === 'dark' || mode === 'light') document.documentElement.dataset.theme = mode;
  } catch (e) { /* no storage: the page follows the system until the main script runs */ }
})();
