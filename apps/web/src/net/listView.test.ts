import { expect, it } from 'vitest';
import { parseListView, viewFor } from './listView';

it('reads a view it knows, and nothing else', () => {
  expect(parseListView('{"v":1,"view":"line"}')).toEqual({ v: 1, view: 'line' });
  expect(parseListView('{"v":1,"view":"design"}')).toEqual({ v: 1, view: 'design' });
  for (const text of [null, '', '{', 'null', '{"v":2,"view":"line"}', '{"v":1,"view":"poster"}', '{"v":1}']) expect(parseListView(text)).toEqual({ v: 1 });
});

it('gives Card to who chose nothing, and leaves a list with chosen designs as it is', () => {
  expect(viewFor(undefined, { selected: 'classic' })).toBe('card');
  expect(viewFor(undefined, { selected: 'classic', byState: {}, targets: {} })).toBe('card');
  expect(viewFor(undefined, { selected: 'console' })).toBe('design');
  expect(viewFor(undefined, { selected: 'classic', byState: { working: 'pulse' } })).toBe('design');
  expect(viewFor(undefined, { selected: 'classic', targets: { 'agent/m/a': 'pulse' } })).toBe('design');
  expect(viewFor('line', { selected: 'console' })).toBe('line');
});
