// highlight.js ships the same word lists (the elements, attributes and media features of CSS) inside its CSS and its SCSS language.
// In the build SCSS takes them from CSS, so the highlighter's chunk carries them once (t-17982). Nothing is coloured differently.
const NAMES = ['MODES', 'TAGS', 'MEDIA_FEATURES', 'PSEUDO_CLASSES', 'PSEUDO_ELEMENTS', 'ATTRIBUTES'];

/** The part of a language's file before the language itself: its shared lists. */
function lists(code: string, file: string): string {
  const end = code.indexOf('/*\nLanguage:');
  if (end < 0 || NAMES.some((name) => !code.slice(0, end).includes(`const ${name} = `))) throw new Error(`highlight-words-once: ${file} has no such lists; look at the new highlight.js`);
  return code.slice(0, end);
}

/** The CSS language, which also gives its lists away, and the SCSS language, which takes them. */
export function wordsOnce(css: string, scss: string): { css: string; scss: string } {
  const [a, b] = [css, scss].map((code) => code.replace(/\r\n/g, '\n')) as [string, string];
  const shared = lists(a, 'css.js');
  if (shared !== lists(b, 'scss.js')) throw new Error('highlight-words-once: the lists of CSS and SCSS are no longer the same; look at the new highlight.js');
  return { css: `${a}\nexport { ${NAMES.join(', ')} };\n`, scss: `import { ${NAMES.join(', ')} } from './css.js';\n${b.slice(shared.length)}` };
}
