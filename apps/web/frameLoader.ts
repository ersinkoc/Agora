// The plugin frame's loader (`public/plugin-frame.js`) is a file of its own that the build copies as it stands. This takes its comments
// and white space out of the copy (t-18936). Nothing else: it is the border a plugin runs behind, so no name is changed and no check is
// rewritten, and the built file can still be read beside its source. `frameLoader.test.ts` holds both to the same answers.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { minifySync, type Plugin } from 'vite';

export const LOADER = 'plugin-frame.js';

export function lightLoader(source: string): string {
  const { code, errors } = minifySync(LOADER, source, { compress: false, mangle: false, module: false });
  if (errors.length || !code) throw new Error(`frame-loader: ${errors[0]?.message ?? 'nothing came out'}`);
  return code.endsWith('\n') ? code : `${code}\n`;
}

/** After Vite has copied `public/`: the built loader without its comments. Fails when the copy is not there. */
export const frameLoader = (): Plugin => {
  let out = '';
  return {
    name: 'frame-loader',
    apply: 'build',
    configResolved(config) { out = join(config.root, config.build.outDir); },
    writeBundle(options) {
      const path = join(options.dir ?? out, LOADER);
      writeFileSync(path, lightLoader(readFileSync(path, 'utf8')));
    },
  };
};
