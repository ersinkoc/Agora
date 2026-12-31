import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

// `settings.css` and `phone.css` both give a row of Settings' list a least height. Were two such selectors of equal weight, the sheet that
// loads last would win, and that is not the same at every opening (t-18037: 48 px once, 44 px the next time).
const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

/** The weight of a selector made of classes, attributes and element names, in that order; `:where()` weighs nothing. */
function weight(selector: string): string {
  const bare = selector.replace(/:where\([^()]*\)/g, '');
  const classes = bare.match(/\.[\w-]+|\[[^\]]+\]|(?<!:):(?!:)[\w-]+/g)?.length ?? 0;
  const names = bare.replace(/\.[\w-]+|\[[^\]]+\]|:[\w-]+/g, '').match(/[a-z][\w-]*/gi)?.length ?? 0;
  return `${classes}.${names}`;
}

/** The selectors ending in `.kit-row` whose rule sets `min-height`. */
const rows = (css: string) => [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter(([, , body]) => /(?:^|[;\s])min-height:/.test(body!))
  .flatMap(([, selectors]) => selectors!.split(/,(?![^(]*\))/).map((s) => s.trim())).filter((s) => s.endsWith('.kit-row'));

it("a Settings row's least height does not hang on which style sheet loads last", () => {
  const own = rows(read('./settings.css')).filter((s) => s.includes('set-screens__list'));
  const phone = rows(read('../../../phone/phone.css'));
  expect(own).toHaveLength(1);
  expect(phone).toEqual(expect.arrayContaining(['.phone .kit-row', '.page-frame .kit-row']));
  // The phone's height, a finger's 44 px, stands above the list's own.
  for (const other of phone) expect(Number(weight(own[0]!)), `${own[0]} beside ${other}`).toBeLessThan(Number(weight(other)));
});

it('weighs selectors as a browser does', () => {
  expect(weight('.set-screens__list .kit-row')).toBe('2.0');
  expect(weight(':where(.set-screens__list) .kit-row')).toBe('1.0');
  expect(weight("[role='dialog'] .kit-row")).toBe('2.0');
  expect(weight('header.ide-bar .ide-row')).toBe('2.1');
});
