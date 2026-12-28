import { readdirSync, readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { posix } from "node:path";
import { marked } from "marked";
const escape = (s) =>
  s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
const read = (file) =>
  readFileSync("../docs/" + file, "utf8")
    .replaceAll("\r", "")
    .trim();
const markdown = (folder) =>
  readdirSync("../docs/" + folder)
    .filter((f) => f.endsWith(".md"))
    .sort()
    .map((f) => folder + "/" + f);
export function documentation(t, repo) {
  const tr = Object.fromEntries(
    readFileSync("locales/tr.ftl", "utf8")
      .trim()
      .split(/\r?\n/)
      .map((line) => line.split(" = ")),
  );
  // One ordered list drives both editions, including the originally Turkish flow guide.
  const index = "guides/README.md";
  const canonical = (path) =>
    path.replace(/-tr\.md$/, ".md").replace("manual/tr/", "manual/");
  const order = [...read(index).matchAll(/\]\(([\w-]+\.md)/g)].map((m) =>
    canonical("guides/" + m[1]),
  );
  const files = [
    ...new Set([
      index,
      "getting-started.md",
      ...order,
      ...markdown("guides").map(canonical),
      ...markdown("manual"),
      ...markdown("manual/tr").map(canonical),
      "design/backup-restore.md",
      "specs/mesh-tools.md",
      "skills/agora-mesh/SKILL.md",
      "security/threat-model.md",
      "adr/0190-a-host-protocol-for-terminal-agents.md",
    ]),
  ];
  const languages = ["en", "tr"];
  const groupOf = (file) =>
    file.startsWith("manual/")
      ? "manuals"
      : file.startsWith("guides/") || file === "getting-started.md"
        ? "guides"
        : "reference";
  function source(file, lang) {
    if (lang === "en" && file === index)
      return read(index)
        .replace(
          "Your first flow, in Turkish](flow-trial-tr.md)",
          "Your first flow](flow-trial.md)",
        )
        .replace(/^ +\[Türkçe rehber\].*$/m, "")
        .replace(/\n\n11\./, "\n11.");
    if (lang === "en" && file !== "guides/flow-trial.md") return read(file);
    if (lang === "tr" && file.startsWith("manual/"))
      return read(file.replace("manual/", "manual/tr/"));
    if (
      lang === "tr" &&
      ["guides/flow-trial.md", "guides/hub-operations.md"].includes(file)
    )
      return read(file.replace(".md", "-tr.md")).replace(" (Türkçe)", "");
    return readFileSync("translations/" + lang + "/" + file, "utf8")
      .replaceAll("\r", "")
      .trim();
  }
  function page(file, lang) {
    let route = file.slice(0, -3).toLowerCase();
    if (lang === "tr")
      route = route.startsWith("manual/")
        ? route.replace("manual/", "manual/tr/")
        : route + "-tr";
    const slug =
      file === index ? (lang === "en" ? "docs" : "docs/tr") : "docs/" + route;
    // Keep literal pipes in inline code from splitting a Markdown table cell.
    const text = source(file, lang)
      .replace(/^---\n[\s\S]*?\n---\n/, "")
      .trim()
      .replaceAll("Gemini CLI", "Antigravity")
      .replace(
        "agents only), same_workspace, working",
        "agents only), `same_workspace, working",
      )
      .replace(/^ *\|.*$/gm, (row) =>
        row.replace(/`[^`\n]*`/g, (code) => code.replace(/(?<!\\)\|/g, "\\|")),
      );
    const title = text.split("\n")[0].replace(/^# /, "");
    const headings = [];
    const renderer = new marked.Renderer();
    renderer.heading = (html, level, raw, slugger) => {
      headings.push({ level, id: slugger.slug(raw) });
      return "";
    };
    marked.parse(text, { renderer, mangle: false });
    return { file, lang, slug, text, title, headings, group: groupOf(file) };
  }
  const editions = Object.fromEntries(
    languages.map((lang) => [
      lang,
      new Map(files.map((file) => [file, page(file, lang)])),
    ]),
  );
  for (const file of files) {
    const en = editions.en.get(file),
      trPage = editions.tr.get(file);
    if (
      en.headings.map((h) => h.level).join() !==
      trPage.headings.map((h) => h.level).join()
    )
      throw Error("Section mismatch: " + file);
    // New translations keep code samples, command names, links and table rows intact.
    if (file.startsWith("manual/") || file === "guides/hub-operations.md")
      continue;
    function structure(page) {
      const values = [];
      marked.walkTokens(marked.lexer(page.text), (token) => {
        if (token.type === "codespan" || token.type === "code")
          values.push(
            token.type + " " + token.text.trim().replace(/\s+/g, " "),
          );
        if (token.type === "link") values.push("link " + token.href);
        if (token.type === "table")
          values.push("table " + token.header.length + " " + token.rows.length);
        if (token.type === "list") values.push("list " + token.items.length);
      });
      return values.sort();
    }
    const left = structure(en),
      right = structure(trPage);
    const mismatch = Array.from(
      { length: Math.max(left.length, right.length) },
      (_, i) => i,
    ).find((i) => left[i] !== right[i]);
    if (mismatch !== undefined)
      throw Error(
        `Translation mismatch in ${file}: ${left[mismatch]} / ${right[mismatch]}`,
      );
  }
  const search = { en: [], tr: [] };
  const sections = new Set(),
    references = [];
  const pages = languages.flatMap((lang) =>
    files.map((file, current) => {
      const isTr = lang === "tr",
        ui = isTr ? tr : t,
        records = editions[lang],
        peers = [...records.values()];
      const { title, slug, text, group } = records.get(file);
      const other = editions[isTr ? "en" : "tr"].get(file);
      const groups = ["guides", "manuals", "reference"];
      const toc = [];
      let headingIndex = 0;
      const renderer = new marked.Renderer();
      renderer.html = escape;
      renderer.link = (href, _, label) => {
        if (/^[a-z]+:/i.test(href) && !/^https?:/i.test(href)) return label;
        if (!/^(https?:|#)/i.test(href)) {
          const [path, fragment] = href.split("#");
          const target = canonical(
            posix.normalize(posix.join(posix.dirname(file), path)),
          );
          const local = records.get(target);
          let id = fragment;
          if (local && fragment && isTr) {
            const n = editions.en
              .get(target)
              .headings.findIndex((h) => h.id === fragment);
            if (n >= 0) id = local.headings[n].id;
          }
          href =
            (local
              ? "/" + local.slug + "/"
              : target === "../README.md"
                ? "/" + records.get("getting-started.md").slug + "/"
                : repo + "/blob/main/" + posix.normalize("docs/" + target)) +
            (id && target !== "../README.md" ? "#" + id : "");
        } else if (isTr && href.startsWith("#")) {
          const n = editions.en
            .get(file)
            .headings.findIndex((h) => h.id === href.slice(1));
          if (n >= 0) href = "#" + records.get(file).headings[n].id;
        }
        if (href.startsWith("#") || href.startsWith("/docs/")) {
          references.push([
            file,
            href.startsWith("#") ? "/" + slug + "/" + href : href,
          ]);
        }
        return `<a href="${escape(href)}">${label}</a>`;
      };
      renderer.heading = (html, level, raw, slugger) => {
        const id = slugger.slug(raw);
        const alternate = other.headings[headingIndex++].id;
        sections.add("/" + slug + "/#" + id);
        if (level === 2) toc.push(`<a href="#${escape(id)}">${html}</a>`);
        return `<h${level} id="${escape(id)}" data-alternate="${escape(alternate)}">${html}</h${level}>\n`;
      };
      sections.add("/" + slug + "/");
      const content = marked.parse(text, { renderer, mangle: false });
      const clean = (s) =>
        s
          .replace(/<[^>]*>/g, " ")
          .replace(/\s+/g, " ")
          .trim();
      for (const section of content.split(/(?=<h2 id=)/)) {
        const heading = section.match(/^<h2 id="([^"]+)">(.*?)<\/h2>/);
        search[lang].push([
          "/" + slug + "/" + (heading ? "#" + heading[1] : ""),
          title,
          heading ? clean(heading[2]) : "",
          clean(section),
        ]);
      }
      const sidebar = groups
        .map((g) => {
          const topics = peers.filter((e) => e.group === g);
          return (
            "<strong>" +
            ui[g] +
            "</strong>" +
            topics
              .map(
                (e) =>
                  '<a href="/' +
                  e.slug +
                  '/" ' +
                  (file === e.file ? 'aria-current="page"' : "") +
                  ">" +
                  escape(e.title) +
                  "</a>",
              )
              .join("")
          );
        })
        .join("");
      function adjacent(e, dir) {
        return e
          ? `<a href="/${e.slug}/">${dir}<br><b>${escape(e.title)}</b></a>`
          : "<span></span>";
      }
      const body = `<div class="library">
 <aside><div class="languages" role="group" aria-label="${ui.language}">${["en", "tr"].map((l) => `<a lang="${l}" hreflang="${l}" href="/${lang === l ? slug : other.slug}/" ${lang === l ? 'aria-current="page"' : ""}>${l === "en" ? "English" : "Türkçe"}</a>`).join("")}</div><button id="browse" aria-expanded="false">${ui.browse} ⌄</button>
 <input id="find" type="search" placeholder="${ui.search}" aria-label="${ui.search}" autocomplete="off">
 <div id="results" data-empty="${ui.empty}" hidden></div><div id="topics">${sidebar}</div></aside>
 <div class="reading" lang="${lang}"><small>${ui.docs} / ${ui[group]}</small>${isTr && ["security/threat-model.md", "specs/mesh-tools.md", "adr/0190-a-host-protocol-for-terminal-agents.md"].includes(file) ? `<p>${tr.translationNote} <a lang="tr" hreflang="en" href="/${other.slug}/">${tr.original}</a></p>` : ""}${content}
 <div class="adjacent">${adjacent(peers[current - 1], ui.prev)}${adjacent(peers[current + 1], ui.next)}</div></div>
 ${toc.length ? `<div class="contents"><strong>${ui.onpage}</strong>${toc.join("")}</div>` : ""}</div>
 <script defer src="/docs.js"></script>`;
      return [slug, escape(title), body, lang];
    }),
  );
  for (const [file, target] of references) {
    if (!sections.has(decodeURI(target)))
      throw Error(`${file} links to missing ${target}`);
  }
  mkdirSync("dist/docs", { recursive: true });
  for (const lang of ["en", "tr"])
    writeFileSync(
      "dist/docs/search-" + lang + ".json",
      JSON.stringify(search[lang]),
    );
  return pages;
}
