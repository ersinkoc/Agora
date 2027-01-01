import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path/posix';
import { expect, it } from 'vitest';
import { namesIn, templatesIn } from './messageUse';

// A part that opens later brings its own words (docs/design/performance.md, "A rarely opened card brings its own words"). A word that a
// place without that file also shows would be drawn there as its id. So this follows the imports: the window's start and every part
// that is loaded later, each with all it imports. Whatever holds code that names a part's word must hold that part's words too.
// It sees a key written out and one built from a fixed beginning (`office-${x}`). It cannot see a key that comes whole from elsewhere,
// so a manifest's label is refused here by itself.

const PARTS = readdirSync('../../locales/en').filter((f) => !['cli.ftl', 'desktop.ftl', 'errors.ftl', 'main.ftl', 'notify.ftl', 'tui.ftl', 'web.ftl'].includes(f));

// Built from a value whose words are all in web.ftl (`off`, `on`, `unreadable`): the part's own keys only begin the same.
// Or an id of something else: a flow's notice in the list of notices.
const NOT_THE_PARTS: Record<string, string> = { 'src/components/ReachSettings.tsx': '^reach-proxy-[\\w-]+?$', 'src/net/notices.ts': '^flow-[\\w-]+?$' };

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (name === 'gen') return [];
    return statSync(path).isDirectory() ? files(path) : /\.tsx?$/.test(path) && !/\.test\.tsx?$/.test(path) && !['testSetup.ts', 'messageUse.ts'].includes(name) ? [path] : [];
  });
}

// A template with no fixed beginning (`${id}-hint`) is nearly always an element's id: counted only where it is a message's key.
const built = (source: string): RegExp[] => [
  ...templatesIn(source).filter((re) => !re.source.startsWith('^[\\w-]+?')),
  ...[...source.matchAll(/\bt\(\s*(`\$\{[^`]*`)/g)].flatMap((m) => templatesIn(m[1] as string)),
];

const found = (from: string, to: string): string | undefined =>
  [to, `${to}.ts`, `${to}.tsx`, `${to}/index.ts`, `${to}/index.tsx`].map((p) => join(dirname(from), p)).find((p) => existsSync(p) && statSync(p).isFile());

it('a word kept with a part is named only where that part\'s words are loaded', () => {
  const sources = new Map(files('src').map((path) => [path, readFileSync(path, 'utf8')]));
  const imports = new Map<string, string[]>();
  const roots = new Set(['src/main.tsx']);
  for (const [path, source] of sources) {
    const own = [...source.matchAll(/^(?:import|export)\s(?!type\b)(?:[^'";]*?\sfrom\s*)?['"](\.[^'"]+)['"]/gm)];
    imports.set(path, own.flatMap((m) => found(path, m[1] as string) ?? []));
    for (const m of source.matchAll(/\bimport\(\s*['"](\.[^'"]+)['"]\s*\)/g)) {
      const to = found(path, m[1] as string);
      if (to) roots.add(to);
    }
  }
  expect(roots.size).toBeGreaterThan(20);
  const loaded = (root: string, seen = new Set<string>()): Set<string> => {
    if (!seen.has(root)) { seen.add(root); for (const next of imports.get(root) ?? []) loaded(next, seen); }
    return seen;
  };
  const held = [...roots].map((root) => ({ root, with: loaded(root) }));
  const labels = new Set(['../../manifests'].flatMap(function toml(dir: string): string[] {
    return readdirSync(dir).flatMap((n) => statSync(join(dir, n)).isDirectory() ? toml(join(dir, n)) : [...readFileSync(join(dir, n), 'utf8').matchAll(/^label = "([\w-]+)"/gm)].map((m) => m[1] as string));
  }));
  const web = readFileSync('../../locales/en/web.ftl', 'utf8');
  const wrong: string[] = [];
  expect(PARTS).toContain('reach-proxy.ftl');
  for (const file of PARTS) {
    const ids = [...readFileSync(`../../locales/en/${file}`, 'utf8').matchAll(/^(-?[a-zA-Z][\w-]*) *=/gm)].map((m) => m[1] as string);
    const brings = [...sources].filter(([, s]) => s.includes(`locales/en/${file}?raw`)).map(([p]) => p);
    expect(brings, file).toHaveLength(1);
    for (const id of ids) {
      if (labels.has(id)) wrong.push(`${file} ${id}: a manifest's label`);
      if (new RegExp(`\\{\\s*${id}\\s*[}.(]`).test(web)) wrong.push(`${file} ${id}: another message in web.ftl shows it`);
    }
    for (const [path, source] of sources) {
      const names = namesIn(source);
      const templates = built(source).filter((re) => re.source !== NOT_THE_PARTS[path]);
      const used = ids.filter((id) => names.has(id) || templates.some((re) => re.test(id)));
      if (!used.length) continue;
      for (const { root, with: all } of held) {
        if (all.has(path) && !all.has(brings[0] as string)) wrong.push(`${file} ${used.slice(0, 3).join(' ')}: ${path}, loaded by ${root}`);
      }
    }
  }
  expect(wrong).toEqual([]);
}, 60_000);
