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
  const guides = markdown("guides");
  const index = "guides/README.md";
  const order = [...read(index).matchAll(/\]\(([\w-]+\.md)/g)].map(
    (m) => "guides/" + m[1],
  );
  const files = [
    index,
    "getting-started.md",
    ...new Set([...order, ...guides.filter((f) => f !== index)]),
    ...markdown("manual"),
    ...markdown("manual/tr"),
    "design/backup-restore.md",
    "specs/mesh-tools.md",
    "skills/agora-mesh/SKILL.md",
    "security/threat-model.md",
    "adr/0190-a-host-protocol-for-terminal-agents.md",
  ];
  const records = new Map(
    files.map((file) => {
      const text = read(file)
        .replace(/^---\n[\s\S]*?\n---\n/, "")
        .trim()
        .replaceAll("Gemini CLI", "Antigravity");
      const title = text.split("\n")[0].replace(/^# /, "");
      const slug =
        file === index ? "docs" : "docs/" + file.slice(0, -3).toLowerCase();
      const group =
        file.includes("/tr/") || file.endsWith("-tr.md")
          ? t.turkish
          : file.startsWith("manual/")
            ? t.manuals
            : file === index ||
                file.startsWith("guides/") ||
                file === "getting-started.md"
              ? t.guides
              : t.reference;
      return [file, { file, title, slug, group, text }];
    }),
  );
  const trIndex = "tr-index";
  const turkish = (r) => r.group === t.turkish;
  const turkishGuides = [...records.values()].filter(
    (r) => turkish(r) && r.file.startsWith("guides/"),
  );
  records.set(trIndex, {
    file: trIndex,
    title: tr.intro,
    slug: "docs/tr",
    group: t.turkish,
    text: [
      "# " + tr.intro,
      tr.summary,
      "## " + tr.setup,
      tr.install,
      "**Linux / macOS**",
      "```sh\ncurl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh\n```",
      "**Windows PowerShell**",
      "```powershell\nirm https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1 | iex\n```",
      "## " + tr.first,
      tr.run,
      "## " + tr.join,
      tr.pair,
      "## " + tr.guides,
      turkishGuides
        .map((r) => "- [" + r.title + "](" + r.file + ")")
        .join("\n"),
    ]
      .join("\n\n")
      .replaceAll("<code>", String.fromCharCode(96))
      .replaceAll("</code>", String.fromCharCode(96)),
  });
  const groups = [t.guides, t.manuals, t.reference, t.turkish];
  const entries = groups.flatMap((g) =>
    [...records.values()].filter((r) => r.group === g),
  );
  const search = { en: [], tr: [] };
  const sections = new Set();
  const references = [];
  const pages = entries.map(({ file, title, slug, group, text }, i) => {
    const isTr = group === t.turkish,
      lang = isTr ? "tr" : "en",
      ui = isTr ? tr : t;
    const peers = entries
      .filter((e) => turkish(e) === isTr)
      .sort((a, b) => Number(b.file === trIndex) - Number(a.file === trIndex));
    const current = peers.findIndex((e) => e.file === file);
    const pair = file.startsWith("manual/")
      ? isTr
        ? file.replace("manual/tr/", "manual/")
        : file.replace("manual/", "manual/tr/")
      : isTr
        ? file.replace("-tr.md", ".md")
        : file.replace(".md", "-tr.md");
    const other =
      (pair !== file ? records.get(pair) : undefined) ??
      records.get(isTr ? index : trIndex);
    if (file === index)
      text = text
        .split("\n")
        .filter((line) => !line.includes("-tr.md)"))
        .join("\n");
    const toc = [];
    const renderer = new marked.Renderer();
    renderer.html = escape;
    renderer.link = (href, _, label) => {
      if (/^[a-z]+:/i.test(href) && !/^https?:/i.test(href)) return label;
      if (!/^(https?:|#)/i.test(href)) {
        const [path, fragment] = href.split("#");
        const target = posix.normalize(posix.join(posix.dirname(file), path));
        const local = records.get(target);
        href =
          (local
            ? "/" + local.slug + "/"
            : target === "../README.md"
              ? "/docs/getting-started/"
              : repo + "/blob/main/" + posix.normalize("docs/" + target)) +
          (fragment && target !== "../README.md" ? "#" + fragment : "");
      }
      if (href.startsWith("#") || href.startsWith("/docs/")) {
        references.push([
          file,
          href.startsWith("#") ? "/" + slug + "/" + href : href,
        ]);
      }
      return `<a href="${escape(href)}">${label}${isTr && href.startsWith("/docs/") && !href.includes("/tr/") && !href.includes("-tr/") ? " (EN)" : ""}</a>`;
    };
    renderer.heading = (html, level, raw, slugger) => {
      const id = slugger.slug(raw);
      sections.add("/" + slug + "/#" + id);
      if (level === 2) toc.push(`<a href="#${escape(id)}">${html}</a>`);
      return `<h${level} id="${escape(id)}">${html}</h${level}>\n`;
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
    const sidebar = (isTr ? [tr.guides, tr.manuals] : groups.slice(0, 3))
      .map((g) => {
        const topics = peers.filter((e) =>
          isTr
            ? (e.file.startsWith("manual/") ? tr.manuals : tr.guides) === g
            : e.group === g,
        );
        return (
          "<strong>" +
          g +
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
 <div class="reading" lang="${group === t.turkish ? "tr" : "en"}"><small>${ui.docs} / ${isTr ? (file.startsWith("manual/") ? tr.manuals : tr.guides) : group}</small>${content}
 <div class="adjacent">${adjacent(peers[current - 1], ui.prev)}${adjacent(peers[current + 1], ui.next)}</div></div>
 ${toc.length ? `<div class="contents"><strong>${ui.onpage}</strong>${toc.join("")}</div>` : ""}</div>
 <script defer src="/docs.js"></script>`;
    return [slug, escape(title), body, lang];
  });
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
