import { expect, it } from 'vitest';
import { drawsOwnDesign, parseListView, rowView, VIEWS, viewFor } from './listView';

it('reads a view it knows, and nothing else', () => {
  expect(parseListView('{"v":1,"view":"line"}')).toEqual({ v: 1, view: 'line' });
  expect(parseListView('{"v":1,"view":"design"}')).toEqual({ v: 1, view: 'design' });
  for (const text of [null, '', '{', 'null', '{"v":2,"view":"line"}', '{"v":1,"view":"poster"}', '{"v":1}']) expect(parseListView(text)).toEqual({ v: 1 });
});

it('keeps the working agents in detail beside any view, and never over a design', () => {
  expect(parseListView('{"v":1,"view":"line","working":true}')).toEqual({ v: 1, view: 'line', working: true });
  expect(parseListView('{"v":1,"working":true}')).toEqual({ v: 1, working: true });
  expect(parseListView('{"v":1,"view":"line","working":"yes"}')).toEqual({ v: 1, view: 'line' });
  expect(rowView('line', true, 'working')).toBe('detail');
  expect(rowView('line', true, 'needs-you')).toBe('line');
  expect(rowView('card', false, 'working')).toBe('card');
  expect(rowView('design', true, 'working')).toBe('design');
});

it('gives Card to who chose nothing, and leaves a list with chosen designs as it is', () => {
  expect(viewFor(undefined, { selected: 'classic' })).toBe('card');
  expect(viewFor(undefined, { selected: 'classic', byState: {}, targets: {} })).toBe('card');
  expect(viewFor(undefined, { selected: 'console' })).toBe('design');
  expect(viewFor(undefined, { selected: 'classic', byState: { working: 'pulse' } })).toBe('design');
  expect(viewFor(undefined, { selected: 'classic', targets: { 'agent/m/a': 'pulse' } })).toBe('design');
  expect(viewFor('line', { selected: 'console' })).toBe('line');
});

it('draws an agent’s own design in Card and Detailed, never in Line', () => {
  expect(VIEWS.filter(drawsOwnDesign)).toEqual(['card', 'detail']);
});
