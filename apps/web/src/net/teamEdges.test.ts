import { describe, expect, it } from 'vitest';
import { teamEdges } from './teamEdges';

// t-5807: the Team tab's lines from fixed boxes. jsdom has no layout, so the boxes are given; the browser measures the real ones.
const owner = { x: 100, y: 0, w: 120, h: 30 };
const leader = { x: 80, y: 60, w: 160, h: 80 };
const columns = [
  { head: { x: 16, y: 200, w: 140, h: 20 }, cards: [{ x: 32, y: 230, w: 124, h: 60 }, { x: 32, y: 300, w: 124, h: 60 }] },
  { head: { x: 176, y: 200, w: 140, h: 20 }, cards: [{ x: 192, y: 230, w: 124, h: 60 }] },
];
const wrapped = [...columns, { head: { x: 16, y: 420, w: 140, h: 20 }, cards: [{ x: 32, y: 450, w: 124, h: 60 }] }];
const wrappedTwo = [...wrapped, { head: { x: 176, y: 420, w: 140, h: 20 }, cards: [{ x: 192, y: 450, w: 124, h: 60 }] }];
const byKey = (edges: ReturnType<typeof teamEdges>) => new Map(edges.map((e) => [e.key, e.d]));

describe('teamEdges', () => {
  it('runs owner → leader, a trunk to the bus, and one line per column with a tick into each card', () => {
    const edges = byKey(teamEdges({ owner, leader, columns }));
    expect([...edges.keys()]).toEqual(['owner', 'trunk', 'bus:0', 'col:0', 'tick:0:0', 'tick:0:1', 'col:1', 'tick:1:0']);
    expect(edges.get('owner')).toBe('M160 30V60');
    expect(edges.get('trunk')).toBe('M160 140V170');
    expect(edges.get('bus:0')).toBe('M22 170H182');
    expect(edges.get('col:0')).toBe('M22 170V320');
    expect(edges.get('tick:0:0')).toBe('M22 250H32');
  });
  it('reaches a wrapped row down the first column\'s own line, one line with elbows, never a second line beside it', () => {
    const edges = byKey(teamEdges({ owner, leader, columns: wrapped }));
    expect(edges.get('bus:0')).toBe('M22 170H182');
    expect(edges.get('rail')).toBe('M22 170V404');
    // The wrapped row's only column sits on the rail: no bus, the rail turns straight into its line.
    expect(edges.has('bus:1')).toBe(false);
    expect(edges.get('col:2')).toBe('M22 404V470');
    // Every vertical line runs on a column's own x: nothing doubles the left side, and nothing crosses a card.
    for (const [key, d] of edges) if (key.startsWith('col:') || key === 'rail') expect(d.startsWith('M22 ') || d.startsWith('M182 ')).toBe(true);
  });
  it('gives a wrapped row of several columns its own bus in the gap above it, from the rail', () => {
    const edges = byKey(teamEdges({ owner, leader, columns: wrappedTwo }));
    expect(edges.get('bus:1')).toBe('M22 404H182');
    expect(edges.get('col:3')).toBe('M182 404V470');
  });
  it('feeds the columns from the owner when there is no leader', () => {
    expect(byKey(teamEdges({ owner, columns })).get('trunk')).toBe('M160 30V115');
  });
  it('draws nothing without a top or without columns', () => {
    expect(teamEdges({ columns })).toEqual([]);
    expect(teamEdges({ owner, leader, columns: [] }).map((e) => e.key)).toEqual(['owner']);
  });
  it('is the same for the same boxes', () => {
    expect(teamEdges({ owner, leader, columns: wrapped })).toEqual(teamEdges({ owner: { ...owner }, leader: { ...leader }, columns: wrapped.map((c) => ({ ...c })) }));
  });
});
