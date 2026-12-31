import { readFileSync } from 'node:fs';
import hljs from 'highlight.js/lib/core';
import { describe, expect, it } from 'vitest';
import { wordsOnce } from './highlightWords';

const read = (name: string) => readFileSync(new URL(`./node_modules/highlight.js/es/languages/${name}.js`, import.meta.url), 'utf8');
const address = (code: string) => `data:text/javascript;base64,${Buffer.from(code).toString('base64')}`;
const language = async (code: string) => ((await import(/* @vite-ignore */ address(code))) as { default: Parameters<typeof hljs.registerLanguage>[1] }).default;

const SAMPLE = `@use "sass:math";
@media (min-width: 40em) and (prefers-reduced-motion: reduce) { a.any:hover > svg path::before { color: #fff; } }
$gap: 4px; // a note
@mixin box($size) { width: math.div($size, 2); &:nth-child(2n + 1) { margin: -$gap auto !important; } }
article, my-part, #main [data-x="1"] { --own: 1; font-family: "Inter", serif; grid-template-columns: repeat(2, 1fr); accent-color: red; }
@supports (display: grid) { .card { @include box(10px); @extend %base; background: url("a.png"); scroll-snap-align: start; } }
/* the end */`;

describe('the word lists of CSS and SCSS', () => {
  it('are in the build once, and both languages colour as before', async () => {
    const css = read('css'), scss = read('scss');
    const once = wordsOnce(css, scss);
    expect(once.css.length + once.scss.length).toBeLessThan(css.length + scss.length - 15_000);
    hljs.registerLanguage('css-before', await language(css));
    hljs.registerLanguage('scss-before', await language(scss));
    hljs.registerLanguage('css-once', await language(once.css));
    hljs.registerLanguage('scss-once', await language(once.scss.replace("'./css.js'", `'${address(once.css)}'`)));
    for (const name of ['css', 'scss']) {
      const colour = (kind: string) => hljs.highlight(SAMPLE, { language: `${name}-${kind}`, ignoreIllegals: true }).value;
      expect(colour('before')).toContain('hljs-attribute');
      expect(colour('once')).toBe(colour('before'));
    }
  });

  it('stop the build when a new highlight.js changes them', () => {
    const css = read('css'), scss = read('scss');
    expect(() => wordsOnce(css, scss.replace("'accent-color'", "'accent'"))).toThrow(/no longer the same/);
    expect(() => wordsOnce(css.replace('const ATTRIBUTES = ', 'const NAMES = '), scss)).toThrow(/no such lists/);
  });
});
