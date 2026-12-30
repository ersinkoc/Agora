import { describe, expect, it } from 'vitest';
import { type Action, type Workspace, findPane, reduce, tryLayout, visiblePanes, workspaceOf } from './engine';
import { MAX_DEPTH, MAX_PANES, bindOf, defaultLayout, depthOf, isValid, panesOf } from './tree';

function deepest(): Workspace {
  let ws = workspaceOf(defaultLayout());
  for (let i = 0; i < MAX_DEPTH - 1; i++) ws = reduce(ws, { type: 'split', pane: ws.focus!, direction: i % 2 === 0 ? 'row' : 'column', panel: 'agent', bind: { agent: 'a' + i } });
  expect(depthOf(ws.layout.root)).toBe(MAX_DEPTH);
  return ws;
}

describe('adding a pane to a saved layout at maximum depth', () => {
  const cases: [string, Action][] = [
    ['agent from the board', { type: 'open', agent: 'new' }],
    ['link to a request', { type: 'open', agent: 'new', answer: true }],
    ['reopen', { type: 'reopen', pane: { type: 'pane', id: 'old', panel: 'agent', bind: { agent: 'new' } } }],
    ['terminal panel', { type: 'show', panel: 'terminal', bind: { agent: 'new' } }],
    ['split', { type: 'split', pane: deepest().focus!, direction: 'column', bind: { agent: 'new' }, panel: 'agent' }],
  ];
  it.each(cases)('%s takes the front', (_, action) => {
    const ws = deepest();
    const next = reduce(ws, action);
    expect(isValid(next.layout)).toBe(true);
    expect(bindOf(findPane(next.layout, next.focus)!)).toBe('new');
    expect(visiblePanes(next).map(bindOf)).toContain('new');
    expect(panesOf(next.layout.root)).toHaveLength(MAX_DEPTH + 1);
  });
  it('explains where the pane opened and rejects an oversized import intact', () => {
    const ws = deepest();
    const result = tryLayout(ws, { type: 'open', agent: 'new' });
    expect(result.instead).toBe('row');
    const children = Array.from({ length: MAX_PANES + 1 }, (_, i) => ({ type: 'pane' as const, panel: 'empty', id: 'p' + i }));
    const layout = { ...ws.layout, root: { type: 'tabs' as const, active: 0, children } };
    expect(tryLayout(ws, { type: 'replace', layout })).toEqual({ ws, limit: 'too-many' });
  });
  it('dragging a pane onto a deep target still moves it', () => {
    let ws = deepest();
    ws = reduce(ws, { type: 'split', pane: panesOf(ws.layout.root)[0]!.id, direction: 'row' });
    const moved = reduce(ws, { type: 'move', pane: ws.focus!, target: deepest().focus!, place: 'bottom' });
    expect(moved).not.toBe(ws);
    expect(moved.focus).toBe(ws.focus);
    expect(isValid(moved.layout)).toBe(true);
  });
  it('can still activate a hidden agent at capacity', () => {
    const ws = reduce(deepest(), { type: 'preset', preset: '1x1', agents: Array.from({ length: MAX_PANES }, (_, i) => 'a'+i) });
    expect(visiblePanes(reduce(ws, { type: 'open', agent: 'a17' })).map(bindOf)).toEqual(['a17']);
  });
});
