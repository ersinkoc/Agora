import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { templatesIn } from './messageUse';

const names = (source: string, key: string) => templatesIn(source).some((re) => re.test(key));

it('finds a key built from a fixed beginning or end', () => {
  expect(names('t(`team-role-${role}`)', 'team-role-leader')).toBe(true);
  expect(names('t(`${id}-hint`)', 'sound-hint')).toBe(true);
  expect(names("t('office-' + x)", 'office-title')).toBe(true);
  expect(names('t(`team-role-${role}`)', 'team-name')).toBe(false);
});

it('finds one inside another template, and the ones after it', () => {
  const nested = 'const a = `${t(`cards-${field}`)} · ${n}`; const b = t(`pack-${x}`);';
  expect(names(nested, 'cards-context')).toBe(true);
  expect(names(nested, 'pack-hint')).toBe(true);
  expect(names('`${a ? `deep-${b ? `deeper-${c}` : d}` : ""}`', 'deeper-x')).toBe(true);
  expect(names('`${`flow-${a}`}-hint`', 'flow-x')).toBe(true);
  // A lone backtick before it (in a comment or a pattern) hides nothing.
  expect(names('/`/.test(s); t(`cards-${field}`)', 'cards-context')).toBe(true);
});

it('takes no code between two templates for a key', () => {
  expect(templatesIn('f(`one-a`, x-y, `two-b`)')).toEqual([]);
  expect(templatesIn('`a b-${c}`')).toEqual([]);
  expect(templatesIn('`open-${x')).toEqual([]);
});

it('sees that an agent\'s card names what it counts', () => {
  expect(names(readFileSync('src/components/CardFace.tsx', 'utf8'), 'cards-count-mode')).toBe(true);
});
