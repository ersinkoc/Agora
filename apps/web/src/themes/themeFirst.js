// The saved light or dark (t-12496) and the page's own colour in it (t-18999), before the first paint: the main script sets the theme
// some frames later. vite.config.ts puts this before the styles as a classic script of its own (the page policy allows no inline one).
// themes/store.ts decides both and writes them; themeFirst.test.ts holds the two together. Safe mode reads nothing stored.
(function () {
  try {
    if (new URLSearchParams(location.search).has('safe')) return;
    var kv = window.localStorage, root = document.documentElement, mode = kv.getItem('agora.theme');
    if (mode === 'dark' || mode === 'light') root.dataset.theme = mode;
    var ground = kv.getItem('agora.theme.ground.v1');
    if (!ground) return;
    var light = mode === 'light' || (mode !== 'dark' && window.matchMedia('(prefers-color-scheme: light)').matches);
    ground = ground.split(',')[light ? 1 : 0];
    if (/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(ground)) root.style.setProperty('--surface-0', ground);
  } catch (e) { /* no storage: the page is plain until the main script runs */ }
})();
