// React ships as CommonJS, so the bundler writes each use of it as a member of one object: `(0, Q.jsx)(…)`, `(0, Z.useState)(…)`, 16,238 times
// in the whole build of round 90 (12,408 of them `jsx` and `jsxs`). In the build, `react` and `react/jsx-runtime` are small modules that hand
// React's own functions on by name, so a use is one short name (t-19457). They are the same functions of the same single copy; the dev server
// and the tests have React as it is.
// A missing name in an `import` stops the build. Radix asks by a computed name (`useId`, `useInsertionEffect`, `useEffectEvent`, `use`), so one
// of those missing here would be silent: Radix would go its fallback way.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

/** The file of each module that says what it exports in production, beside the file the bundler resolves it to. */
const FILES: Record<string, string> = { react: 'cjs/react.production.js', 'react/jsx-runtime': 'cjs/react-jsx-runtime.production.js' };
const MARK = '\0react-names:';

/** The names a production file of React exports. One it does not export is in no list, so importing it stops the build. */
export function exportedNames(code: string): string[] {
  const names = [...new Set([...code.matchAll(/^\s*exports\.([A-Za-z_$][\w$]*) =/gm)].map((match) => match[1]!))];
  if (!names.includes('Fragment')) throw new Error("react-names: React's production file does not export as it did; look at the new React");
  return names;
}

/** The module that hands the names on. `path` is React's own file. */
export function namesModule(path: string, names: readonly string[]): string {
  return [`import own from ${JSON.stringify(path)};`, 'export default own;', ...names.map((name) => `export const ${name} = own.${name};`)].join('\n');
}

type Resolver = { resolve: (source: string, importer?: string, options?: { skipSelf?: boolean }) => Promise<{ id: string } | null> };

export function reactNames() {
  const own = new Map<string, string>();
  return {
    name: 'react-names',
    apply: 'build' as const,
    enforce: 'pre' as const,
    async resolveId(this: Resolver, source: string, importer: string | undefined, options: { kind?: string }) {
      // A `require` (react-dom's) keeps React's own file: it wants the object.
      if (!Object.hasOwn(FILES, source) || options.kind === 'require-call') return null;
      const found = await this.resolve(source, importer, { skipSelf: true });
      if (!found) return null;
      const known = own.get(source);
      if (known !== undefined && known !== found.id) throw new Error(`react-names: two copies of ${source}: ${known} and ${found.id}`);
      own.set(source, found.id);
      return MARK + source;
    },
    load(id: string) {
      if (!id.startsWith(MARK)) return null;
      const source = id.slice(MARK.length);
      const path = own.get(source)!;
      return namesModule(path, exportedNames(readFileSync(join(dirname(path), FILES[source]!), 'utf8')));
    },
  };
}
