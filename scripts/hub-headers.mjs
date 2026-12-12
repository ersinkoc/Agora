// The response headers the hub sends for a path of the web app, read from crates/agora-hub/src/web.rs (its constants, line continuations
// joined), so a browser test served by Node runs under exactly the hub's page policies: the window's for every path, and the plugin
// frame page's own for that one path (ADR-0114 Amendment A). `web.rs` tests the same headers per path.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// `fileURLToPath`, not `.pathname`, which is `/D:/…` on Windows.
const root = fileURLToPath(new URL('..', import.meta.url));
const rs = readFileSync(join(root, 'crates/agora-hub/src/web.rs'), 'utf8');
function constant(name) {
  const m = new RegExp(`const ${name}: &str = "((?:[^"\\\\]|\\\\.)*)";`, 's').exec(rs);
  if (!m) throw new Error(`web.rs: no constant ${name}`);
  // A Windows checkout has CR LF line ends; a `\` left before the CR would stay in the header, which Node refuses.
  return m[1].replace(/\\\r?\n\s*/g, '');
}
export const APP_CSP = constant('APP_CSP');
export const PLUGIN_FRAME_CSP = constant('PLUGIN_FRAME_CSP');
export const PLUGIN_FRAME_PATH = constant('PLUGIN_FRAME_PATH');
// The app's pages and the frame page are `no-cache`; `private, no-store` is only for answers of the API (`Page::Private`), never a file. A
// file under `assets/` (named by its content's hash) is kept for good (`Page::Hashed`, t-6524). The hub also sends a file it stores
// deflated as gzip to a browser that asks; a Node server here sends it as it is, which a browser reads the same.
export const HASHED_CACHE = 'public, max-age=31536000, immutable';
if (!/X-Frame-Options: \{frame_options\}/.test(rs) || !/Page::PluginFrame => \("SAMEORIGIN", PLUGIN_FRAME_CSP\)/.test(rs)
  || !/Page::App(?: \| Page::Hashed)?(?: \| Page::Private)? => \("DENY", APP_CSP\)/.test(rs)
  || !/Cache-Control: \{cache\}/.test(rs) || !/Page::App \| Page::PluginFrame => "no-cache"/.test(rs)
  || !rs.includes(`Page::Hashed => ${JSON.stringify(HASHED_CACHE)},`)
  || !/parts\.next\(\) == Some\(Component::Normal\("assets"\.as_ref\(\)\)\) && parts\.next\(\)\.is_some\(\)/.test(rs)) {
  throw new Error('web.rs: the per-path headers are not the ones this helper reproduces');
}

// The frame page's policy names the page's own origin beside 'self' when the request's Host parses strictly (`plugin_frame_csp` in
// web.rs, t-318): checked here so this helper changes with it.
if (!/fn plugin_frame_csp\(host: &str\) -> String/.test(rs) || !/\.replacen\(\s*"script-src 'self' blob:",\s*&format!\("script-src 'self' \{o\} blob:"\),\s*1,?\s*\)/.test(rs)
  || !/\.replacen\(\s*"style-src 'self' blob:",\s*&format!\("style-src 'self' \{o\} blob:"\),\s*1,?\s*\)/.test(rs)) {
  throw new Error('web.rs: the frame page\'s origin rule is not the one this helper reproduces');
}

// The window's page names its own WebSocket origin in `connect-src` when the Host parses strictly and is not a loopback name (`app_csp`
// in web.rs, t-583 W002): checked here so this helper changes with it.
if (!/fn app_csp\(host: &str, frames: &str\) -> String/.test(rs) || !/format!\("connect-src 'self' wss:\/\/\{a\} ws:\/\/\{a\}"\)/.test(rs)
  || !/crate::proxy::loopback_name/.test(rs)) {
  throw new Error('web.rs: the window page\'s connect-src rule is not the one this helper reproduces');
}

/** `host_authority` of web.rs: `H[:P]` from a Host header, or null when it does not parse strictly. */
function hostAuthority(host) {
  const h = String(host ?? '').trim();
  const end = h.lastIndexOf(']');
  const name = end >= 0 ? h.slice(0, end + 1) : (h.includes(':') ? h.slice(0, h.lastIndexOf(':')) : h);
  if (!name || name.length > 253 || !/^[A-Za-z0-9.\-[\]:]+$/.test(name)) return null;
  const bracketed = name.length > 2 && name.startsWith('[') && name.endsWith(']');
  if (bracketed ? !(name.slice(1, -1).includes(':') && /^[0-9A-Fa-f:.]+$/.test(name.slice(1, -1))) : /[:[\]]/.test(name)) return null;
  const rest = h.slice(name.length);
  let port = '';
  if (rest) {
    if (!/^:[0-9]{1,5}$/.test(rest)) return null;
    const p = Number(rest.slice(1));
    if (p < 1 || p > 65535) return null;
    port = `:${p}`;
  }
  return `${name}${port}`;
}

/** `frame_origins` of web.rs: `https://H[:P] http://H[:P]` from a Host header, or null when it does not parse strictly. */
export function frameOrigins(host) {
  const a = hostAuthority(host);
  return a === null ? null : `https://${a} http://${a}`;
}

/** `loopback_name` of proxy.rs. */
const loopbackName = (name) => name === 'localhost' || name === '::1' || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(name)
  || /^(0{0,4}:){2,7}0{0,3}1$/.test(name) || /^::ffff:127\./i.test(name);

/** `app_csp` of web.rs for the window's page (no previews framed): `connect-src 'self' wss://A ws://A` for a Host that parses and is not a
 * loopback name, else the plain policy. */
export function appCsp(host) {
  const a = hostAuthority(host);
  const name = a === null ? '' : a.replace(/:\d+$/, '').replace(/^\[|\]$/g, '');
  if (a === null || loopbackName(name)) return APP_CSP;
  return APP_CSP.replace("connect-src 'self' ws: wss:", `connect-src 'self' wss://${a} ws://${a}`);
}

/** `hashed_asset` of web.rs: a path inside the `assets/` folder, its empty and `.` parts dropped. */
const isHashed = (path) => { const parts = path.split('?')[0].split('/').filter((p) => p && p !== '.'); return parts[0] === 'assets' && parts.length > 1; };

/** Whether `path` is answered with the window's page: index.html, or a route without a file extension. */
const isPage = (path) => { const p = path.split('?')[0]; if (p.startsWith('/api/') || p.startsWith('/probe')) return false; return p.endsWith('.html') && p.split('/').pop() !== PLUGIN_FRAME_PATH.slice(1) || !/\.[A-Za-z0-9]+$/.test(p); };

// The frame page's own `<meta>` policy is written from the header's, less `sandbox` and `frame-ancestors` (`plugin_frame_page` in
// web.rs, t-2295): checked here so this helper changes with it.
const META_CSP = '<meta http-equiv="Content-Security-Policy" content="';
if (!/fn plugin_frame_page<'a>\(body: &'a \[u8\], host: &str\)/.test(rs) || !rs.includes(`const META_CSP: &str = ${JSON.stringify(META_CSP)};`)
  || !/!d\.starts_with\("sandbox "\) && !d\.starts_with\("frame-ancestors "\)/.test(rs)
  || !/\(Page::PluginFrame, _\) => \{\s*respond_with\(\s*&mut stream,\s*200,\s*a\.content_type,\s*&plugin_frame_page\(&a\.body, &host\),/.test(rs)) {
  throw new Error('web.rs: the frame page\'s own <meta> rule is not the one this helper reproduces');
}

/** The body of a 200 answer for `path`, as the hub serves `body` to a request with Host `host`: the frame page's first
 * `<meta http-equiv="Content-Security-Policy">` gets the header's policy less what only a header can say; every other file is as it is. */
export function hubBody(path, body, host = undefined) {
  if (path.split('?')[0] !== PLUGIN_FRAME_PATH) return body;
  const text = Buffer.from(body).toString('latin1');
  const at = text.indexOf(META_CSP);
  if (at < 0) return body;
  const start = at + META_CSP.length;
  const end = text.indexOf('"', start);
  if (end < 0) return body;
  const meta = hubHeaders(path, true, host)['content-security-policy'].split('; ')
    .filter(d => !d.startsWith('sandbox ') && !d.startsWith('frame-ancestors ')).join('; ');
  return Buffer.from(text.slice(0, start) + meta + text.slice(end), 'latin1');
}

/** The headers of a 200 answer for `path` (without its query); `framePage` is false when the hub has no such file (a 404). `host` is
 * the request's Host header: the frame page's policy then names its origin, as the hub's does (without it, the plain policy). */
export function hubHeaders(path, framePage = true, host = undefined) {
  const frame = framePage && path.split('?')[0] === PLUGIN_FRAME_PATH;
  const origins = frame ? frameOrigins(host) : null;
  const frameCsp = origins
    ? PLUGIN_FRAME_CSP.replace("script-src 'self' blob:", `script-src 'self' ${origins} blob:`).replace("style-src 'self' blob:", `style-src 'self' ${origins} blob:`)
    : PLUGIN_FRAME_CSP;
  return {
    'x-content-type-options': 'nosniff',
    'x-frame-options': frame ? 'SAMEORIGIN' : 'DENY',
    'referrer-policy': 'no-referrer',
    // The window's page (index.html, or a route the hub answers with it) names its own WebSocket origin; every other file is plain.
    'content-security-policy': frame ? frameCsp : (isPage(path) ? appCsp(host) : APP_CSP),
    // A file found under `assets/` is kept for good; a page (the shell's answer to a route there too), the frame page and a 404 are not.
    'cache-control': framePage && !frame && !isPage(path) && isHashed(path) ? HASHED_CACHE : 'no-cache',
  };
}
