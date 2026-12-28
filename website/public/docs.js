(() => {
  const search = one("#find"),
    results = one("#results"),
    topics = one("#topics"),
    browse = one("#browse");
  for (const block of many(".reading pre,.reading table")) block.tabIndex = 0;
  const language = document.documentElement.lang;
  const fold = (value) => value.toLocaleLowerCase(language).normalize("NFC");
  function syncSection() {
    let id;
    try {
      id = decodeURIComponent(location.hash.slice(1));
    } catch {
      id = "";
    }
    const other = document.getElementById(id)?.dataset.alternate;
    for (const link of many(
      ".languages a:not([aria-current]), .reading a[hreflang]",
    ))
      link.hash = other || "";
  }
  syncSection();
  window.addEventListener("hashchange", syncSection);
  browse.onclick = () => {
    const open = browse.getAttribute("aria-expanded") !== "true";
    browse.setAttribute("aria-expanded", open);
    if (open) {
      search.value = "";
      filter();
      reveal();
    }
  };
  function reveal() {
    const active = one("#topics [aria-current]");
    topics.scrollTop = active.offsetTop - topics.clientHeight / 3;
  }
  reveal();
  let index;
  async function filter() {
    const q = fold(search.value).trim();
    results.hidden = !q;
    topics.hidden = !!q;
    if (!q) return;
    results.textContent = "…";
    try {
      index ??= fetch(
        "/docs/search-" + document.documentElement.lang + ".json",
      ).then((r) => r.json());
      const data = await index;
      if (fold(search.value).trim() !== q) return;
      const matches = data.filter((row) =>
        fold(row.slice(1).join(" ")).includes(q),
      );
      matches.sort(
        (a, b) =>
          Number(fold(b[1]).includes(q)) - Number(fold(a[1]).includes(q)),
      );
      results.textContent = matches.length ? "" : results.dataset.empty;
      for (const [url, title, heading] of matches.slice(0, 40)) {
        const a = document.createElement("a");
        a.href = url;
        a.textContent = title + (heading ? " · " + heading : "");
        results.append(a);
      }
      results.scrollTop = 0;
    } catch {
      index = null;
      results.hidden = true;
      topics.hidden = false;
      browse.setAttribute("aria-expanded", "true");
      for (const a of topics.querySelectorAll("a"))
        a.hidden = !fold(a.textContent).includes(q);
    }
  }
  search.oninput = () => {
    for (const a of topics.querySelectorAll("a")) a.hidden = false;
    filter();
  };
  search.onkeydown = (e) => {
    if (e.key === "Enter" && search.value) results.querySelector("a")?.click();
    if (e.key === "Escape") {
      search.value = "";
      filter();
    }
  };
  results.onclick = () => {
    search.value = "";
    filter();
    browse.setAttribute("aria-expanded", "false");
  };
})();
