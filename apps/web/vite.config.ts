import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { SHARED_ID_FILES, localeModule, runtimeLocale } from './localeBuild';
import { pageScriptText } from './pageScript';
import { pruneCodecs } from './pruneEncode';
import { tableCodecs } from './codecTable';
import { wordsOnce } from './highlightWords';
import { lightShaders } from './shaderText';
import { withoutJson } from './threeJson';
import { reactNames } from './reactNames';
import { withoutXr } from './threeXr';
import { frameLoader } from './frameLoader';
import { prepareTestCache } from './testCache';

const fsModuleCachePath = prepareTestCache(fileURLToPath(new URL('./node_modules/.vitest-cache-by-days', import.meta.url)));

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

// The word lists CSS and SCSS share are in the highlighter's chunk once (highlightWords.ts, t-17982).
const highlightWordsOnce = {
  name: 'highlight-words-once',
  apply: 'build' as const,
  enforce: 'pre' as const,
  transform(code: string, id: string) {
    const match = /[\\/]highlight\.js[\\/]es[\\/]languages[\\/](css|scss)\.js$/.exec(id);
    if (!match) return null;
    const other = readFileSync(id.replace(/s?css\.js$/, match[1] === 'css' ? 'scss.js' : 'css.js'), 'utf8');
    return { code: match[1] === 'css' ? wordsOnce(code, other).css : wordsOnce(other, code).scss, map: null };
  },
};

// The 3D library's shader texts without their indents (shaderText.ts, t-17982).
const shadersWithoutIndents = {
  name: 'shaders-without-indents',
  apply: 'build' as const,
  enforce: 'pre' as const,
  transform(code: string, id: string) {
    return /[\\/]node_modules[\\/]three[\\/]build[\\/]three\.module\.js$/.test(id) ? { code: lightShaders(code), map: null } : null;
  },
};

// The 3D library without the methods that write and read its own file format (threeJson.ts, t-17982).
const threeWithoutJson = {
  name: 'three-without-json',
  apply: 'build' as const,
  enforce: 'pre' as const,
  transform(code: string, id: string) {
    return /[\\/]node_modules[\\/]three[\\/]build[\\/]three\.core\.js$/.test(id) ? { code: withoutJson(code), map: null } : null;
  },
};

// The 3D library's renderer without its headset part (threeXr.ts, t-18936).
const threeWithoutXr = {
  name: 'three-without-xr',
  apply: 'build' as const,
  enforce: 'pre' as const,
  transform(code: string, id: string) {
    return /[\\/]node_modules[\\/]three[\\/]build[\\/]three\.module\.js$/.test(id) ? { code: withoutXr(code), map: null } : null;
  },
};

// A small classic script of its own beside the window's: from this origin, as the page policy allows no inline one. In the build its name
// carries its content's hash, so the hub lets it be kept for good like every other file in assets/ and only the first visit waits for it.
const pageScript = (name: string, file: string, injectTo: 'head-prepend' | 'body', words: Record<string, string> = {}) => {
  // The name is made from the text that is sent, as the hub lets a name in assets/ be kept for good.
  const source = pageScriptText(file, readFileSync(new URL(file, import.meta.url), 'utf8'));
  const fileName = `assets/${name}-${createHash('sha256').update(source).digest('base64url').replace(/[-_]/g, '').slice(0, 8)}.js`;
  let built = false;
  return {
    name: `page-script-${name}`,
    configResolved(config: { command: string }) { built = config.command === 'build'; },
    generateBundle(this: { emitFile: (file: { type: 'asset'; fileName: string; source: string }) => string }) { this.emitFile({ type: 'asset', fileName, source }); },
    transformIndexHtml: () => [{ tag: 'script', attrs: { src: built ? `/${fileName}` : file.slice(1), ...words }, injectTo }],
  };
};
// The saved light or dark before the first paint (t-12496), so before the styles.
const themeFirst = () => pageScript('themeFirst', './src/themes/themeFirst.js', 'head-prepend');
// A page whose window script the browser dropped starts again once (src/entryCheck.js): the last of the document, after all it looks at.
// No language is loaded there, so its tag carries the one word its button is read out by, in each language, from locales/.
const entryCheck = () => {
  const locales = new URL('../../locales/', import.meta.url);
  const words = readdirSync(locales).flatMap((lang) => {
    const word = /^app-updated-reload = (.+)$/m.exec(readFileSync(new URL(`${lang}/web.ftl`, locales), 'utf8'))?.[1];
    return word ? [[`data-${lang}`, word]] : [];
  });
  return pageScript('entryCheck', './src/entryCheck.js', 'body', Object.fromEntries(words));
};

// The window in two chunks (t-15604). A place loaded on its own shares modules with the window, and the bundler by itself puts every such
// share in a chunk of its own: they compress worse apart, so the window grew with each place taken out of it. What `windowMain.tsx`
// imports directly or through its imports, without what the entry (`main.tsx`) has already, stays together here, in two: the protocol's
// code, which imports nothing of ours and seldom changes, and the rest. In one file it is as small but slower to a first drawing, as a
// browser prepares the files of a page side by side and each of them on one thread (docs/design/performance.md).
const windowModules = new Set<string>();
// A project's pages are always fetched together, so what only they have is one file (t-19457). The component samples, which only the
// browser scripts open, are one file too: opening one of them fetches all. What another part opens too stays as the bundler puts it.
const projectModules = new Set<string>(), galleryModules = new Set<string>();
const GALLERY = ['/src/galleryScreens.tsx', '/src/components/kit/KitGallery.tsx', '/src/components/PolishGallery.tsx', '/src/flows/OfflineFlowGallery.tsx'];
const isProtocol = /[\\/]src[\\/]gen[\\/]|[\\/]src[\\/]net[\\/]messageTable\.ts$|[\\/]node_modules[\\/](?:protobufjs|@protobufjs|long)[\\/]/;
const windowChunks = [
  { name: 'protocol', priority: 1, test: (id: string) => windowModules.has(id) && isProtocol.test(id), includeDependenciesRecursively: false },
  { name: 'windowMain', test: (id: string) => windowModules.has(id), includeDependenciesRecursively: false },
  { name: 'boardProject', test: (id: string) => projectModules.has(id), includeDependenciesRecursively: false },
  { name: 'galleryScreens', test: (id: string) => galleryModules.has(id), includeDependenciesRecursively: false },
];
const windowInTwo = {
  name: 'window-in-two-chunks',
  apply: 'build' as const,
  buildEnd(this: { getModuleIds: () => Iterable<string>; getModuleInfo: (id: string) => { importedIds: readonly string[]; dynamicallyImportedIds: readonly string[] } | null }) {
    const reach = (file: string) => {
      const from = [...this.getModuleIds()].filter((id) => id.endsWith(file));
      if (from.length !== 1) throw new Error(`window-in-two-chunks: expected one ${file}, found ${from.length}`);
      return along(from);
    };
    const along = (from: readonly string[]) => {
      const seen = new Set(from);
      for (const id of seen) for (const next of this.getModuleInfo(id)?.importedIds ?? []) seen.add(next);
      return seen;
    };
    const entry = reach('/src/main.tsx');
    windowModules.clear();
    for (const id of reach('/src/windowMain.tsx')) if (!entry.has(id)) windowModules.add(id);
    const project = reach('/src/shell/boardProject.tsx'), gallery = new Set(GALLERY.flatMap((file) => [...reach(file)]));
    // What every other part that loads on its own takes along.
    const parts = new Set([...this.getModuleIds()].flatMap((id) => [...this.getModuleInfo(id)?.dynamicallyImportedIds ?? []]));
    const own = (id: string) => id.endsWith('/src/shell/boardProject.tsx') || GALLERY.some((file) => id.endsWith(file));
    const others = along([...parts].filter((id) => !own(id)));
    projectModules.clear();
    galleryModules.clear();
    for (const id of project) if (!entry.has(id) && !windowModules.has(id) && !others.has(id)) projectModules.add(id);
    for (const id of gallery) if (!entry.has(id) && !windowModules.has(id) && !others.has(id) && !project.has(id)) galleryModules.add(id);
  },
  // A language's words are waited for before the first paint, also of the sign-in, which has no window yet (t-19525).
  generateBundle(_: unknown, bundle: Record<string, { type: string; name?: string; imports?: string[] }>) {
    const words = Object.entries(bundle).filter(([, chunk]) => /^locale[A-Z]/.test(chunk.name ?? ''));
    if (!words.length) throw new Error('window-in-two-chunks: no language has a chunk named locale…, so this check sees none');
    for (const [file] of words) {
      const taken = new Set([file]);
      for (const at of taken) for (const next of bundle[at]?.imports ?? []) taken.add(next);
      if ([...taken].some((at) => bundle[at]?.name === 'windowMain')) throw new Error(`window-in-two-chunks: ${file} takes the whole window along`);
    }
  },
};

export default defineConfig({
  build: { rolldownOptions: { output: { codeSplitting: { groups: windowChunks } } } },
  plugins: [longWithoutWasm, reactNames(), highlightWordsOnce, shadersWithoutIndents, threeWithoutXr, threeWithoutJson, frameLoader(), themeFirst(), entryCheck(), windowInTwo, react(), tailwindcss(), {
    name: 'prune-unused-codecs',
    apply: 'build',
    enforce: 'pre',
    transform(code, id) {
      if (!/[\\/]src[\\/]gen[\\/]agora\.js$/.test(id)) return null;
      const pruned = pruneCodecs(code, fileURLToPath(new URL('./src', import.meta.url)));
      // AGORA_WRITTEN_CODECS=1 leaves every message written out, as protobufjs does: to settle whether a fault is the table's (t-16954).
      return { code: process.env.AGORA_WRITTEN_CODECS === '1' ? pruned : tableCodecs(pruned).code, map: null };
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
      // Selected parts share their EN/TR IDs too; the existing owner still brings both languages.
      if (!SHARED_ID_FILES.has(match[2]!)) return `export default ${JSON.stringify(runtimeLocale(source))};`;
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
  test: {
    environment: 'node', setupFiles: ['src/testSetup.ts'], maxWorkers: process.platform === 'win32' ? 4 : undefined,
    fsModuleCachePath,
  },
});
