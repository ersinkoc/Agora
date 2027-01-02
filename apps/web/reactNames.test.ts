import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { describe, expect, it } from 'vitest';
import { exportedNames, namesModule, reactNames } from './reactNames';

const require = createRequire(import.meta.url);
const own = (source: string) => require.resolve(source);
const production = (file: string) => readFileSync(new URL(`./node_modules/react/cjs/${file}.production.js`, import.meta.url), 'utf8');

describe("React's names in the build (t-19457)", () => {
  it.each([['react', 'react'], ['react/jsx-runtime', 'react-jsx-runtime']])('%s: every name production React has, and no other', (source, file) => {
    // In a process of its own: here React is the development one, which has more names.
    const keys = execFileSync(process.execPath, ['-p', `JSON.stringify(Object.keys(require(${JSON.stringify(own(source))})))`], { env: { ...process.env, NODE_ENV: 'production' }, encoding: 'utf8', windowsHide: true });
    expect(exportedNames(production(file)).sort()).toEqual((JSON.parse(keys) as string[]).sort());
  });

  it('hands on the function itself', () => {
    expect(namesModule('C:/r/index.js', ['jsx'])).toBe('import own from "C:/r/index.js";\nexport default own;\nexport const jsx = own.jsx;');
  });

  it('stops when React no longer exports as it did', () => {
    expect(() => exportedNames('export function useState() {}')).toThrow('look at the new React');
  });

  it('leaves a require and every other module alone, and refuses a second copy', async () => {
    const plugin = reactNames();
    const at = (id: string) => ({ resolve: async () => ({ id }) });
    expect(plugin.apply).toBe('build');
    expect(await plugin.resolveId.call(at('/a/index.js'), 'react', '/x.js', { kind: 'require-call' })).toBeNull();
    expect(await plugin.resolveId.call(at('/a/index.js'), 'react-dom', '/x.js', { kind: 'import-statement' })).toBeNull();
    expect(await plugin.resolveId.call(at('/a/index.js'), 'react', '/x.js', { kind: 'import-statement' })).toBe('\0react-names:react');
    await expect(plugin.resolveId.call(at('/b/index.js'), 'react', '/y.js', { kind: 'import-statement' })).rejects.toThrow('two copies');
  });
});
