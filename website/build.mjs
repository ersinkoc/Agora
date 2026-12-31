import { documentation } from "./docs.mjs";
import { readFileSync, writeFileSync, mkdirSync, cpSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL(".", import.meta.url)));
const read = (p) => readFileSync(p, "utf8").trim();
const t = Object.fromEntries(
  read("locales/en/site.ftl")
    .split(/\r?\n/)
    .map((line) => line.split(" = ")),
);
const repo = "https://github.com/ersinkoc/Agora",
  home = "https://" + read("public/CNAME");
const release = repo + "/releases";
const history = read(process.env.SITE_CHANGELOG || "../CHANGELOG.md")
  .replaceAll("\r", "")
  .split(/^## (?=\d)/m)
  .slice(1, 7);
const version = "v" + history[0].split("\n")[0];
if (process.env.SITE_RELEASE && version !== process.env.SITE_RELEASE)
  throw Error(
    `Release notes mismatch: ${version} vs ${process.env.SITE_RELEASE}`,
  );
const sample = "0.3.101";
cpSync("public", "dist", { recursive: true });
cpSync(
  "../docs/screenshots/" + sample + "/home-dark.png",
  "dist/screens/home-dark.png",
);
cpSync("../apps/web/public/icon.svg", "dist/icon.svg");
const all = (s, f) => s.split("|").map(f).join("");
const link = (url, label, cls = "") =>
  `<a class="${cls}" href="${url}">${label}</a>`;
const logo = link(
  "/",
  `<img src="/icon.svg" width="36" height="36" alt="">${t.name}`,
  "brand",
);
const icons = {
  usage: "M4 20V9m8 11V4m8 16v-7",
  download: "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
  light:
    "M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  mouse: "M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0zM12 6v4",
  dark: "M21 12a9 9 0 1 1-9-9 7 7 0 0 0 9 9Z",
  menu: "M3 6h18M3 12h18M3 18h18",
  arrow: "M3 12h18m-7-7 7 7-7 7",
  play: "M6 4v16l13-8Z",
  chat: "M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-6 4V6a2 2 0 0 1 2-2Z",
  tasks: "M4 4h16v16H4zM9 4v16m6-16v16",
  bot: "M5 7h14a2 2 0 0 1 2 2v9H3V9a2 2 0 0 1 2-2ZM12 3v4M8 11v3m8-3v3M1 11v4m22-4v4",
  terminal: "M3 5l7 7-7 7m10 0h8",
  team: "M9 5a3 3 0 1 0 0 .1M3 20v-3a6 6 0 0 1 12 0v3M16 4q6 3 0 6m2 3q4 1 4 7",
  git: "M5 3v13m0 5a2.5 2.5 0 1 1 .1 0M18 8a2.5 2.5 0 1 1 .1 0M18 8q0 8-11 9",
  shield: "M12 2l9 4q0 12-9 16Q3 18 3 6zM8 11l3 3 5-5",
  sync: "M21 10A9 9 0 0 0 4 8M4 3v5h5m-6 6a9 9 0 0 0 17 2m0 5v-5h-5",
  system: "M2 4h20v13H2zM12 17v4m-5 0h10",
  screen: "M2 4h20v13H2zM12 17v4m-5 0h10",
};
const icon = (k) =>
  `<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${icons[k]}"/></svg>`;
const nav =
  link("/#features", t.features) +
  link("/#demo", t.screenshots) +
  link("/docs/", t.docs) +
  link("/changelog/", t.changelog);
const header = `<a class="skip" href="#main">${t.skip}</a><header><div class="wrap bar">${logo}<nav id="nav">${nav}</nav>
<div class="tools"><button class="trigger" aria-label="${t.appearance}" aria-expanded="false" aria-controls="prefs">${all(t.themes, (s) => '<span data-choice="' + s.toLowerCase() + '">' + icon(s.toLowerCase()) + "<span>" + s + "</span></span>")}<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M2 4l4 4 4-4" stroke="currentColor" fill="none"/></svg></button>
<div id="prefs" hidden role="dialog" aria-label="${t.appearance}"><strong>${t.appearance}</strong><p>${t.style}</p><div>${all(t.themes, (s, i) => '<button data-theme="' + s.toLowerCase() + '" data-hint="' + t.scheme.split("|")[i] + '"><span class="mini" aria-hidden="true"><span></span>' + icon(s.toLowerCase()) + "</span>" + s + "</button>")}</div><p id="scheme" aria-live="polite"></p></div>
<button id="motion" title="${t.motion}" aria-label="${t.motion}">${icon("mouse")}</button>
${link(repo, '<img src="/github.svg" width="19" height="19" alt=""><span>GitHub</span>', "github")}
${link("/download/", t.download + icon("download"), "btn primary small")}
<button class="menu" aria-label="${t.menu}" aria-expanded="false" aria-controls="nav">${icon("menu")}</button></div></div></header>`;
const footer = `<footer><div class="wrap"><div class="columns"><div>${logo}<p>${t.intro}</p><small>${t.tag}</small></div>
<div><b>${t.product}</b>${nav}${link("/download/", t.download)}</div>
<div><b>${t.resources}</b>${link("/docs/", t.start)}${link("/brand/", t.brand)}${link("/privacy/", t.privacy)}${link(release, t.release)}</div>
<div><b>${t.source}</b>${link(repo, "GitHub ↗")}${link(repo + "/blob/main/CONTRIBUTING.md", t.contribute)}${link(repo + "/blob/main/LICENSE", t.license)}</div></div>
<a class="oxog-studio" href="https://oxog.net">${read("oxog.svg")}<div class="oxog-copy"><span class="oxog-eyebrow">${t.studio.toUpperCase()}</span><h2>${t.slogan}</h2><p>${t.promo}</p></div><span class="oxog-studio-link">${t.meet} ↗</span></a>
<div class="bottom"><span>© ${new Date().getUTCFullYear()} oxog.net. ${t.rights}</span>${link(release, version)}</div></div></footer>`;
const tools = [
  ["claude-acp", "Claude Code"],
  ["codex-acp", "Codex"],
  ["opencode", "OpenCode"],
  ["wrongstack", "WrongStack"],
  ["antigravity", "Antigravity"],
];
const agents = tools
  .map(([id, label]) => {
    if (id !== "antigravity")
      cpSync(
        "../manifests/agents/" +
          (id === "wrongstack" ? "" : "registry/") +
          "icons/" +
          id +
          ".svg",
        "dist/" + id + ".svg",
      );
    return `<span><img src="/${id}.svg" alt="" width="26" height="26">${label}</span>`;
  })
  .join("");
const featurePaths = [
  "guides/add-an-agent",
  "guides/board",
  "manual/layouts",
  "guides/team",
  "guides/keep-confined-agents-running",
  "guides/remote-hub",
  "guides/flow-permission",
  "guides/usage-plan-limits",
  "guides/conversation-download",
];
function cards(text, icons) {
  const items = text.split("|");
  if (
    items.length !== featurePaths.length * 2 ||
    icons.length !== featurePaths.length
  )
    throw Error("Feature links and cards must match");
  return `<div class="cards">${featurePaths.map((path, i) => `<article>${icon(icons[i])}<h3>${link("/docs/" + path + "/", items[i * 2] + " ›")}</h3><p>${items[i * 2 + 1]}</p></article>`).join("")}</div>`;
}
const escape = (s) =>
  s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
function bullets(entry, section, limit) {
  const body = entry.split("### " + section + "\n")[1]?.split("\n###")[0] || "";
  return body
    .split(/^- /m)
    .slice(1, limit === undefined ? undefined : limit + 1)
    .map(
      (s) =>
        `<li>${escape(s.trim()).replace(/\x60([^\x60]+)\x60/g, "<code>$1</code>")}</li>`,
    )
    .join("");
}
const highlights = bullets(history[0], "In short", 3);
const waves = Array.from({ length: 24 }, (_, i) => {
  const d = `M-20 ${70 + i * 16} C260 ${570 - i * 12} 460 ${40 + i * 18} 740 305 S1150 ${590 - i * 21} 1460 ${80 + i * 16}`;
  return (
    `<path d="${d}"/>` +
    (i % 6
      ? ""
      : `<path d="${d}" class="spark" style="animation-delay:-${i / 3}s"/>`)
  );
}).join("");
const landing = `<div class="waves" aria-hidden="true"><svg viewBox="0 0 1440 620" preserveAspectRatio="none">${waves}</svg></div>
<div class="hero"><div><a class="badge" href="/changelog/"><i></i> ${version} · ${t.stage} ›</a>
<h1>${t.intro}</h1><p>${t.description}</p>
<div class="actions">${link("/download/", t.start + icon("arrow"), "btn primary")}${link("#demo", icon("play") + t.tour, "btn")}</div>
<small class="systems">macOS &nbsp; / &nbsp; Linux &nbsp; / &nbsp; Windows</small></div></div>
<section id="demo" aria-label="${t.inside}">
<div class="demoBar"><img src="/icon.svg" width="25" alt=""><b id="crumb"></b><span> / ${t.demoProject}</span>
<div class="demoControls"><span><i></i> ${t.sample}</span><button id="autoplay"></button><button id="step" title="${t.step}" aria-label="${t.step}">${icon("arrow")}</button><button id="restart" title="${t.reset}" aria-label="${t.reset}">${icon("sync")}</button></div></div>
<div class="viewport"><iframe id="client" loading="lazy" src="/console/?demo-team-post#/demo" title="${t.inside}"></iframe></div>
<div class="demoFoot"><span id="counts"></span><span>${t.offline}</span></div></section>
<script type="application/json" id="words">${JSON.stringify(Object.fromEntries(Object.entries(t).slice(Object.keys(t).indexOf("inside"), Object.keys(t).indexOf("quick"))))}</script><script src="/demo.js"></script>
<div class="agents"><small>${t.agents}</small>${agents}</div>
<section id="features"><small>${t.features}</small><h2>${t.overview}</h2>${cards(t.cards, ["terminal", "team", "git", "shield", "sync", "screen", "tasks", "usage", "chat"])}</section>
${highlights ? `<section class="latest"><div><small>${t.latest}</small><h2>${version}</h2>${link("/changelog/", t.changelog + " →")}</div><ul>${highlights}</ul></section>` : ""}`;
const log = history
  .map((entry) => {
    const v = "v" + entry.split("\n")[0],
      update = bullets(entry, "Before you update");
    return `<article><h2>${escape(v)}</h2><ul>${bullets(entry, "In short")}</ul>${update ? `<details><summary>${t.beforeUpdate}</summary><ul>${update}</ul></details>` : ""}${link(release + "/tag/" + encodeURIComponent(v), t.notes + " ↗")}</article>`;
  })
  .join("");
const download = `<p>${version} · ${t.stage}</p><div class="tabs">${all(t.platforms, (s, i) => `<button data-platform="${i}">${s}</button>`)}</div>
<div class="command"><code></code><button class="btn" data-copied="${t.copied}" data-error="${t.manual}">${t.copy}</button></div><p>${t.after}</p>
${link("/docs/", t.start + " →")}<h2>${t.desktop}</h2><div class="guides">${["macos-arm64.dmg", "linux-amd64.deb", "linux-x86_64.AppImage", "windows-x64.setup.exe"].map((s) => link(release + "/latest/download/agora-desktop-" + s, s + icon("download"), "btn")).join("")}</div>${link(release + "/latest", t.binaries + " ↗")}`;
const pages = [
  ["", t.name, landing],
  ...documentation(t, repo),
  ["download", t.install, download],
  ["changelog", t.history, log],
  [
    "brand",
    t.brand,
    `<img width="180" alt="" src="/icon.svg"><p><a download href="/icon.svg">${t.mark} ↓</a></p>`,
  ],
  [
    "privacy",
    t.privacy,
    `<p>${t.policy}</p><p>${t.trust}</p>${link("/docs/security/threat-model/", t.model)}`,
  ],
  ["404", t.missing, link("/", t.back)],
];
const urls = [];
for (const [slug, heading, body, lang = "en"] of pages) {
  const path = slug && slug !== "404" ? slug + "/" : "";
  mkdirSync("dist/" + path, { recursive: true });
  const title = slug
    ? heading + " · " + t.name
    : t.name + " — " + t.intro.replace(/<br>/, " ").replace(/<[^>]+>/g, "");
  if (slug !== "404") urls.push(home + "/" + path);
  const html = `<!doctype html><html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${title}</title>
<meta name="description" content="${t.description}"><meta property="og:title" content="${title}"><meta property="og:image" content="${home}/screens/home-dark.png">
<link rel="canonical" href="${home}/${path}"><link rel="icon" href="/icon.svg"><link rel="stylesheet" href="/site.css"><link rel="stylesheet" href="/oxog.css"><link rel="stylesheet" href="/demo.css"><link rel="stylesheet" href="/console.css"><link rel="stylesheet" href="/docs.css"><script src="/site.js"></script></head>
<body>${header}<main class="wrap" id="main">${slug.startsWith("docs") ? body : slug ? `<section class="page"><small>${t[slug] || "404"}</small><h1>${heading}</h1>${body}</section>` : body}</main>${footer}</body></html>`;
  if (!slug.startsWith("docs") && html.includes("undefined"))
    throw Error("Missing content: " + slug);
  writeFileSync(
    "dist/" + path + (slug === "404" ? "404" : "index") + ".html",
    html,
  );
}
writeFileSync(
  "dist/sitemap.xml",
  `<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${urls.map((url) => `<url><loc>${url}</loc></url>`).join("")}</urlset>`,
);
writeFileSync(
  "dist/robots.txt",
  "User-agent: *\nAllow: /\nSitemap: " + home + "/sitemap.xml\n",
);
