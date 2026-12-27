(() => {
  const search = one("#find"),
    results = one("#results"),
    topics = one("#topics"),
    browse = one("#browse");
  for (const block of many(".reading pre,.reading table")) block.tabIndex = 0;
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
    const q = search.value.toLocaleLowerCase().trim();
    results.hidden = !q;
    topics.hidden = !!q;
    if (!q) return;
    results.textContent = "…";
    try {
      index ??= fetch(
        "/docs/search-" + document.documentElement.lang + ".json",
      ).then((r) => r.json());
      const data = await index;
      if (search.value.toLocaleLowerCase().trim() !== q) return;
      const matches = data.filter((row) =>
        row.slice(1).join(" ").toLocaleLowerCase().includes(q),
      );
      matches.sort(
        (a, b) =>
          Number(b[1].toLowerCase().includes(q)) -
          Number(a[1].toLowerCase().includes(q)),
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
        a.hidden = !a.textContent.toLowerCase().includes(q);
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
