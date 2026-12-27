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
  const groups = [t.guides, t.manuals, t.turkish, t.reference];
  const entries = groups.flatMap((g) =>
    [...records.values()].filter((r) => r.group === g),
  );
  const search = [];
  const sections = new Set();
  const references = [];
  const pages = entries.map(({ file, title, slug, group, text }, i) => {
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
        references.push([file, href.startsWith("#") ? "/" + slug + "/" + href : href]);
      }
      return `<a href="${escape(href)}">${label}</a>`;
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
      search.push([
        "/" + slug + "/" + (heading ? "#" + heading[1] : ""),
        title,
        heading ? clean(heading[2]) : "",
        clean(section),
      ]);
    }
    const sidebar = groups
      .map(
        (g) =>
          `<strong>${g}</strong>${entries
            .filter((e) => e.group === g)
            .map(
              (e) =>
                `<a href="/${e.slug}/" ${file === e.file ? 'aria-current="page"' : ""}>${escape(e.title)}</a>`,
            )
            .join("")}`,
      )
      .join("");
    function adjacent(e, dir) {
      return e
        ? `<a href="/${e.slug}/">${dir}<br><b>${escape(e.title)}</b></a>`
        : "<span></span>";
    }
    const body = `<div class="library">
 <aside><button id="browse" aria-expanded="false">${t.browse} ⌄</button>
 <input id="find" type="search" placeholder="${t.search}" aria-label="${t.search}" autocomplete="off">
 <div id="results" hidden></div><div id="topics">${sidebar}</div></aside>
 <div class="reading" lang="${group === t.turkish ? "tr" : "en"}"><small>${t.docs} / ${group}</small>${content}
 <div class="adjacent">${adjacent(entries[i - 1], t.prev)}${adjacent(entries[i + 1], t.next)}</div></div>
 ${toc.length ? `<div class="contents"><strong>${t.onpage}</strong>${toc.join("")}</div>` : ""}</div>
 <script defer src="/docs.js"></script>`;
    return [slug, escape(title), body];
  });
  for (const [file, target] of references) {
    if (!sections.has(decodeURI(target))) throw Error(`${file} links to missing ${target}`);
  }
  mkdirSync("dist/docs", { recursive: true });
  writeFileSync("dist/docs/search.json", JSON.stringify(search));
  return pages;
}
