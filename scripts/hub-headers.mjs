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
// The app's pages and the frame page are `no-cache`; `private, no-store` is only for answers of the API (`Page::Private`), never a file.
if (!/X-Frame-Options: \{frame_options\}/.test(rs) || !/Page::PluginFrame => \("SAMEORIGIN", PLUGIN_FRAME_CSP\)/.test(rs) || !/Page::App(?: \| Page::Private)? => \("DENY", APP_CSP\)/.test(rs)
  || !/Cache-Control: \{cache\}/.test(rs) || !/Page::App \| Page::PluginFrame => "no-cache"/.test(rs)) {
  throw new Error('web.rs: the per-path headers are not the ones this helper reproduces');
}

// The frame page's policy names the page's own origin beside 'self' when the request's Host parses strictly (`plugin_frame_csp` in
// web.rs, t-318): checked here so this helper changes with it.
if (!/fn plugin_frame_csp\(host: &str\) -> String/.test(rs) || !/\.replacen\(\s*"script-src 'self' blob:",\s*&format!\("script-src 'self' \{o\} blob:"\),\s*1,?\s*\)/.test(rs)
  || !/\.replacen\(\s*"style-src 'self' blob:",\s*&format!\("style-src 'self' \{o\} blob:"\),\s*1,?\s*\)/.test(rs)) {
  throw new Error('web.rs: the frame page\'s origin rule is not the one this helper reproduces');
}

/** `frame_origins` of web.rs: `https://H[:P] http://H[:P]` from a Host header, or null when it does not parse strictly. */
export function frameOrigins(host) {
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
  return `https://${name}${port} http://${name}${port}`;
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
    'content-security-policy': frame ? frameCsp : APP_CSP,
    'cache-control': 'no-cache',
  };
}
