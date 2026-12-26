import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { localeModule, runtimeLocale } from './localeBuild';
import { pruneCodecs } from './pruneEncode';

// The release this window is part of (the workspace's version), so a plugin package can say the oldest Agora it runs in (ADR-0114).
const version = /^version = "([^"]+)"/m.exec(readFileSync(new URL('../../Cargo.toml', import.meta.url), 'utf8'))?.[1] ?? '0.0.0';

// `locales/` lives at the repository root and is shared with the Rust code (ADR-0007, ADR-0017). Tailwind is build-time only (ADR-0036).
// `long` (through protobufjs) first tries a tiny WebAssembly module for 64-bit arithmetic; the hub's page policy refuses WebAssembly on
// purpose (no 'wasm-unsafe-eval'), which printed a CSP error at every load before `long` fell back to plain JavaScript. The probe is
// taken out of the bundle, so `long` uses plain JavaScript from the start; the page policy stays as it is.
const longWithoutWasm = {
  name: 'long-without-wasm',
  enforce: 'pre' as const,
  transform(code: string, id: string) {
    if (!/[\\/]node_modules[\\/]long[\\/]/.test(id) || !code.includes('new WebAssembly.Instance')) return null;
    const out = code.replace(/try\s*\{\s*wasm\s*=\s*new WebAssembly\.Instance\([\s\S]*?\}\s*catch\s*(\(\w+\)\s*)?\{[^}]*\}/, '/* WebAssembly probe removed: the page policy refuses it */');
    if (out === code) throw new Error('long-without-wasm: the WebAssembly probe was not found; update the pattern');
    return { code: out, map: null };
  },
};

// The saved light or dark before the first paint (src/themes/themeFirst.js, t-12496): a classic script before the styles, from this
// origin, as the page policy allows no inline one. In the build its name carries its content's hash, so the hub lets it be kept for good
// like every other file in assets/ and only the first visit waits for it.
const themeFirst = () => {
  const source = readFileSync(new URL('./src/themes/themeFirst.js', import.meta.url), 'utf8');
  const fileName = `assets/themeFirst-${createHash('sha256').update(source).digest('base64url').replace(/[-_]/g, '').slice(0, 8)}.js`;
  let built = false;
  return {
    name: 'theme-first',
    configResolved(config: { command: string }) { built = config.command === 'build'; },
    generateBundle(this: { emitFile: (file: { type: 'asset'; fileName: string; source: string }) => string }) { this.emitFile({ type: 'asset', fileName, source }); },
    transformIndexHtml: () => [{ tag: 'script', attrs: { src: built ? `/${fileName}` : '/src/themes/themeFirst.js' }, injectTo: 'head-prepend' as const }],
  };
};

export default defineConfig({
  plugins: [longWithoutWasm, themeFirst(), react(), tailwindcss(), {
    name: 'prune-unused-codecs',
    apply: 'build',
    enforce: 'pre',
    transform(code, id) {
      if (!/[\\/]src[\\/]gen[\\/]agora\.js$/.test(id)) return null;
      return { code: pruneCodecs(code, fileURLToPath(new URL('./src', import.meta.url))), map: null };
    },
  }, {
    name: 'runtime-locales',
    apply: 'build',
    enforce: 'pre',
    load(id) {
      const match = /\/locales\/([^/]+)\/([\w-]+)\.ftl\?raw$/.exec(id);
      if (!match) return null;
      const path = id.slice(0, -4);
      this.addWatchFile(path);
      const source = readFileSync(path, 'utf8');
      // A part's own words come in both languages with its chunk: only the comments go.
      if (match[2] !== 'web' && match[2] !== 'errors') return `export default ${JSON.stringify(runtimeLocale(source))};`;
      if (match[1] === 'en') return localeModule(source);
      const en = path.replace(/\/locales\/[^/]+\//, '/locales/en/');
      this.addWatchFile(en);
      return localeModule(source, { path: en + '?raw', source: readFileSync(en, 'utf8') });
    },
  }],
  define: { __AGORA_VERSION__: JSON.stringify(version) },
  server: { fs: { allow: ['../..'] } },
  // Windows: the default (one worker per logical CPU but one) starts so many jsdom forks that tests hit the 5 s limit under load.
  // Measured on WHITE (32 threads, 2026-12-05), full run: default 31 workers 164 s with 25-27 failures, 16 → 14, 8 → 6, 6 → 0 in
  // 122 s, 4 → 0 in 109-114 s over three runs. Each failing file passes alone. Other systems keep the default.
  test: { environment: 'node', setupFiles: ['src/testSetup.ts'], maxWorkers: process.platform === 'win32' ? 4 : undefined },
});
