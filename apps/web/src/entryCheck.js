// WebKit was seen to cancel, by itself, the scripts a page's document names (2026-12-30): the window never starts and the page stays blank
// until a reload. This small classic script, the last of the document, looks once the page has loaded. Only when nothing is drawn AND no
// answer came for the window's script does it show a button and, once in a tab, reload. A script that came and failed and a file the hub no
// longer has are answers, and stay as they are. The page's own list of loaded files says it: a request that ended without an answer is
// missing there in WebKit, and stands there with the status 0 in Chromium. This script came, so where the list does not even name it (a
// browser that keeps none), the list says nothing, and nothing is done.
(function () {
  var KEY = 'agora.entry.reloaded';
  var own = document.currentScript;
  function answered(src) {
    return performance.getEntriesByName(src, 'resource').some(function (e) { return e.responseStatus !== 0; });
  }
  function look() {
    var root = document.getElementById('root');
    var entry = document.querySelector('script[type=module][src^="/assets/"]');
    if (!root || !entry || !own || !answered(own.src)) return;
    var tried = false;
    try { tried = sessionStorage.getItem(KEY) === '1'; } catch (e) { tried = true; /* no memory of a first try: never a loop */ }
    if (root.childElementCount > 0 || answered(entry.src)) {
      if (tried) try { sessionStorage.removeItem(KEY); } catch (e) { /* nothing was kept */ }
      return;
    }
    // No language is loaded here: the sign alone, in the page's own colours, and for a screen reader the word this script's tag carries.
    var again = document.createElement('button');
    again.type = 'button';
    again.textContent = '\u21bb';
    var lang = String(navigator.language).slice(0, 2);
    if (!own.dataset[lang]) lang = 'en';
    if (own.dataset[lang]) { again.setAttribute('aria-label', own.dataset[lang]); again.lang = lang; }
    again.style.cssText = 'position:fixed;inset:0;margin:auto;width:4rem;height:4rem;font-size:2rem';
    again.addEventListener('click', function () { location.reload(); });
    root.appendChild(again);
    if (tried) return;
    // By itself only when the hub answers (a 404 too): a window without a browser's bar would be left on an error page. Past the browser's
    // kept files, as an older WebKit keeps a failed script for the tab until it is asked for so (net/reloadPage.ts).
    fetch(entry.src, { cache: 'reload' }).then(function () {
      if (!again.isConnected) return; // the window drew after all
      sessionStorage.setItem(KEY, '1');
      location.reload();
    }).catch(function () { /* no answer, or no memory: the button stays */ });
  }
  if (document.readyState === 'complete') look(); else window.addEventListener('load', look);
})();
