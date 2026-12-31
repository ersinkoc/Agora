import { readdirSync, readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

// t-18067: Chrome cannot tell where a rule for "something beside anything" (`.set-card > * + *`, `.set-list > li + li`) belongs, so each
// time something is put into the body or taken out, as each dialog does, it styles anew every element of the page the rule could mean: all
// of them, or every `li`. With `li:where(:not(:first-child))` it draws the same line, where all the children are of one kind, and does not.

const names = (side: string) => /[.#]/.test(side);

/** The places of a selector where what stands before a `+` or `~` names no class, id or attribute. */
function besideAnything(selector: string): string[] {
  // `:is(.a, .b)` names its side; `:not(.a)` and `:nth-child(2n+1)` do not.
  let plain = selector.replace(/\\./g, 'x').replace(/\[[^\]]*\]/g, '.x');
  for (let before = ''; before !== plain;) {
    before = plain;
    plain = plain.replace(/:([\w-]+)\(([^()]*)\)/g, (_, word: string, inner: string) => (/^(?:is|where|has)$/.test(word) && inner.split(',').every(names) ? '.x' : ''));
  }
  return plain.split(',').flatMap((one) => {
    const parts = one.trim().split(/\s*([>+~])\s*|\s+/).filter(Boolean);
    return parts.flatMap((sign, i) => (/^[+~]$/.test(sign) && !names(parts[i - 1] ?? '.x') ? [parts.slice(i - 1, i + 2).join(' ')] : []));
  });
}

const src = new URL('../', import.meta.url);
const files = (readdirSync(src, { recursive: true }) as string[]).map((f) => f.replace(/\\/g, '/')).filter((f) => !f.startsWith('gen/') && !f.includes('.test.'));
const read = (f: string) => readFileSync(new URL(f, src), 'utf8');

it('no style rule is for something beside anything', () => {
  const found: string[] = [];
  let rules = 0;
  for (const f of files.filter((name) => name.endsWith('.css'))) {
    for (const m of read(f).replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{};]+)\{/g)) {
      const selector = m[1]!.trim();
      if (selector.startsWith('@')) continue;
      rules++;
      if (besideAnything(selector).length) found.push(`${f}: ${selector}`);
    }
  }
  // The same written as a class: `[&>*+*]:mt-2`.
  for (const f of files.filter((name) => /\.tsx?$/.test(name))) for (const m of read(f).matchAll(/\[(&[^\]\s'"`]*[+~][^\]\s'"`]*)\]:/g)) {
    if (besideAnything(m[1]!.replace(/&/g, '.x').replace(/_/g, ' ')).length) found.push(`${f}: ${m[1]}`);
  }
  expect(rules).toBeGreaterThan(1000);
  expect(found).toEqual([]);
});

it('knows such a rule however it is written, and lets a rule through that names what stands before', () => {
  for (const bad of ['.set-card > * + *', '.a > * + *::before', '.a > *~*', '.a > :not(:first-child) + :hover', '.a, .b > * + *', ':is(.a) > * + *:nth-child(2n+1)', 'li + li', '.a > li:not(.b) + li', '* + .set-item', '.a span ~ .b > i']) expect(besideAnything(bad), bad).not.toEqual([]);
  for (const good of ['.pane-head:not([data-view]) + *', '.a + li', '.a > :is(.b, .c) ~ :is(.b, .c)', '.a > :where(:not(:first-child))', '.a:nth-child(2n + 1) > *', '[data-x] ~ *']) expect(besideAnything(good), good).toEqual([]);
});

it('the app does not take over what a dialog writes on the body', () => {
  const base = read('design/parts/base.css');
  expect(base).toMatch(/#root \{ pointer-events: auto; \}/);
  expect(base).toMatch(/@property --removed-body-scroll-bar-size \{ syntax: '\*'; inherits: false; \}/);
  // The library still calls it so.
  expect(readFileSync(new URL('../node_modules/react-remove-scroll-bar/dist/es2015/constants.js', src), 'utf8')).toContain("'--removed-body-scroll-bar-size'");
});

// The page behind an open dialog is kept still by the overlay alone, so each window dialog has one, over the whole window and under it.
it('every window dialog lies on an overlay that covers the window', () => {
  let dialogs = 0;
  const bare: string[] = [];
  for (const f of files.filter((name) => name.endsWith('.tsx') && name !== 'components/kit/Dialog.tsx')) {
    for (const portal of read(f).matchAll(/<Dialog\.Portal\b[\s\S]*?<\/Dialog\.Portal>/g)) {
      const contents = portal[0].match(/<Dialog\.Content\b/g)?.length ?? 0;
      const overlay = /<Dialog\.Overlay\b[^>]*className=["{'`]+([^"'`]*)/.exec(portal[0]);
      dialogs += contents;
      if (contents && !(overlay && overlay.index < portal[0].indexOf('<Dialog.Content') && /\b(?:kit-overlay|menu-scrim)\b|\bfixed inset-0\b/.test(overlay[1]!) && !/pointer-events-none/.test(overlay[1]!))) bare.push(`${f}: ${overlay?.[1] ?? 'no overlay'}`);
    }
  }
  const all = files.filter((name) => name.endsWith('.tsx') && name !== 'components/kit/Dialog.tsx').reduce((n, f) => n + (read(f).match(/<Dialog\.Content\b/g)?.length ?? 0), 0);
  expect(dialogs).toBeGreaterThan(50);
  expect(dialogs, 'dialogs outside a portal').toBe(all);
  expect(bare).toEqual([]);
  expect(read('design/parts/kit.css')).toMatch(/\.kit-overlay \{ @apply fixed inset-0 /);
  expect(read('design/parts/shared.css')).toMatch(/\.menu-scrim \{ position: fixed; inset: 0;/);
});
