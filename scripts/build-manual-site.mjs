#!/usr/bin/env node
// Builds the manual (docs/manual/*.md) into a static site: one HTML page per topic and an index, one shared stylesheet, no script and
// nothing fetched from the network. The release workflow zips the result as `manual-<version>.zip` (t-10730).
//
//   node scripts/build-manual-site.mjs OUT_DIR VERSION      (run after `npm ci` in apps/web: `marked` is its dev dependency)
//
// English pages are the source (docs/manual/<topic>.md). A Turkish twin docs/manual/tr/<topic>.md, when there is one, is built under
// OUT_DIR/tr/ and the two pages link to each other; a topic without a twin has no switch. A link to another manual page becomes a
// link to its .html page; any other relative link (an ADR, a source file) is kept as plain text so the site has no dead link.
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, readdirSync, existsSync, writeFileSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const [outArg, version] = process.argv.slice(2);
if (!outArg || !version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version)) {
  console.error('usage: node scripts/build-manual-site.mjs OUT_DIR VERSION (VERSION like 0.3.86)');
  process.exit(2);
}
const out = resolve(outArg);
const { marked } = createRequire(join(root, 'apps/web/package.json'))('marked');

const manual = join(root, 'docs/manual');
const topics = readdirSync(manual).filter((f) => f.endsWith('.md')).map((f) => f.slice(0, -3)).sort();
const twins = (lang) => (existsSync(join(manual, lang)) ? readdirSync(join(manual, lang)).filter((f) => f.endsWith('.md')).map((f) => f.slice(0, -3)) : []);
const tr = new Set(twins('tr'));

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const titleOf = (md, fallback) => (md.match(/^#\s+(.+)$/m)?.[1] ?? fallback).trim();

// Links: a manual page (`themes.md`, `keys.md#x`) → its .html; a link with a scheme or only a fragment stays; anything else relative is
// text. marked 4 hands the renderer the href as written.
function renderer(known) {
  const r = new marked.Renderer();
  r.link = (href, title, text) => {
    const t = title ? ` title="${esc(title)}"` : '';
    if (!href || /^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith('#')) {
      const ext = /^https?:/i.test(href ?? '') ? ' rel="noopener noreferrer"' : '';
      return `<a href="${esc(href ?? '')}"${t}${ext}>${text}</a>`;
    }
    const m = href.match(/^(?:\.\/)?([a-z0-9-]+)\.md(#.*)?$/);
    if (m && known.has(m[1])) return `<a href="${m[1]}.html${m[2] ?? ''}"${t}>${text}</a>`;
    return text;
  };
  return r;
}

const css = `:root{color-scheme:light dark;--bg:#fff;--fg:#1c1f24;--mute:#5c6470;--line:#d9dde3;--code:#f3f5f7;--link:#0b5fd6}
@media(prefers-color-scheme:dark){:root{--bg:#14171b;--fg:#e6e9ee;--mute:#9aa3af;--line:#2c323a;--code:#1d2228;--link:#7ab0ff}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.6 system-ui,-apple-system,"Segoe UI",sans-serif}
header,main,footer{max-width:46rem;margin:0 auto;padding:.75rem 1.25rem}header{display:flex;gap:1rem;justify-content:space-between;border-bottom:1px solid var(--line)}
a{color:var(--link)}h1,h2,h3{line-height:1.25}h2{margin-top:2rem}code,pre{font:.9em ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;background:var(--code);border-radius:4px}
code{padding:.1em .3em}pre{padding:.75rem 1rem;overflow:auto}pre code{padding:0;background:none}
table{border-collapse:collapse;display:block;overflow:auto}th,td{border:1px solid var(--line);padding:.35rem .6rem;text-align:left;vertical-align:top}
footer{color:var(--mute);font-size:.85rem;border-top:1px solid var(--line);margin-top:2rem}ul.topics{padding-left:1.2rem}
`;

const page = ({ lang, title, body, nav, switchTo, home }) => `<!doctype html>
<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${esc(title)}</title><link rel="stylesheet" href="${home}manual.css"></head><body>
<header><a href="${nav.index}">${esc(nav.indexLabel)}</a><span>${switchTo ? `<a href="${switchTo.href}" hreflang="${switchTo.lang}">${esc(switchTo.label)}</a> · ` : ''}v${esc(version)}</span></header>
<main>${body}</main><footer>${esc(nav.footer)} v${esc(version)}</footer></body></html>
`;

const L = {
  en: { indexLabel: 'Manual', footer: 'Manual of release', other: { lang: 'tr', label: 'Türkçe' } },
  tr: { indexLabel: 'Kılavuz', footer: 'Sürümün kılavuzu', other: { lang: 'en', label: 'English' } },
};

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, 'tr'), { recursive: true });
writeFileSync(join(out, 'manual.css'), css);

for (const lang of ['en', 'tr']) {
  const ids = lang === 'en' ? topics : [...tr].sort();
  if (!ids.length) continue;
  const dir = lang === 'en' ? out : join(out, 'tr');
  const home = lang === 'en' ? '' : '../';
  const known = new Set(ids);
  const entries = [];
  for (const id of ids) {
    const md = readFileSync(join(manual, lang === 'en' ? '' : 'tr', `${id}.md`), 'utf8');
    const title = titleOf(md, id);
    entries.push([id, title]);
    const twin = lang === 'en' ? tr.has(id) : topics.includes(id);
    const switchTo = twin ? { href: `${lang === 'en' ? 'tr/' : '../'}${id}.html`, ...L[lang].other } : null;
    const body = marked.parse(md, { renderer: renderer(known), mangle: false });
    writeFileSync(join(dir, `${id}.html`), page({ lang, title, body, nav: { ...L[lang], index: 'index.html' }, switchTo, home }));
  }
  const list = entries.map(([id, t]) => `<li><a href="${id}.html">${esc(t)}</a></li>`).join('\n');
  const idxSwitch = lang === 'en' && tr.size ? { href: 'tr/index.html', ...L.en.other } : lang === 'tr' ? { href: '../index.html', ...L.tr.other } : null;
  writeFileSync(join(dir, 'index.html'), page({ lang, title: L[lang].indexLabel, body: `<h1>${esc(L[lang].indexLabel)}</h1><ul class="topics">\n${list}\n</ul>`, nav: { ...L[lang], index: 'index.html' }, switchTo: idxSwitch, home }));
}
if (!tr.size) rmSync(join(out, 'tr'), { recursive: true, force: true });
console.log(`manual site: ${topics.length} pages (${tr.size} with a Turkish twin) in ${out}`);
