import { minifySync } from 'vite';

// A small classic script of the page (src/entryCheck.js, src/themes/themeFirst.js) as the build writes it: without comments and blanks. It
// runs where the window may not, so nothing newer than what its file is written in comes in: the target is set here, not taken from the
// window's.
export function pageScriptText(file: string, source: string): string {
  const { code, errors } = minifySync(file, source, { module: false, compress: { target: 'es2015' }, mangle: { toplevel: false } });
  if (errors.length || !code) throw new Error(`${file} was not read: ${errors[0]?.message ?? 'nothing is left of it'}`);
  return code.trim();
}
