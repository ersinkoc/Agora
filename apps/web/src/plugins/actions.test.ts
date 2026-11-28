import { describe, expect, it } from 'vitest';
import { type Workspace, reduce, visiblePanes, workspaceOf } from '../layout/engine';
import { type Layout, type LayoutNode, type Pane, MAX_PANES, bindOf, panesOf } from '../layout/tree';
import { applyPlan, planFocus, planOpen } from './actions';

const P = 'plugin.demo.view';
const P2 = 'plugin.demo.other';
const pane = (id: string, panel: string, bind?: Pane['bind']): Pane => ({ type: 'pane', id, panel, ...(bind ? { bind } : {}) });
const wsOf = (root: LayoutNode, extra: Partial<Workspace> = {}): Workspace => ({ ...workspaceOf({ version: 1, root } as Layout), ...extra });
const ids = (ws: Workspace) => panesOf(ws.layout.root).map((p) => p.id).sort();
const ok = <T extends { ok: boolean }>(p: T) => { expect(p.ok).toBe(true); return p as Extract<T, { ok: true }>; };

describe('pane.open (B4)', () => {
  it('opens its panel in a new pane beside the plugin\'s, as split right does, and names that pane to focus', () => {
    const ws = wsOf({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'agent', { agent: 'a' }), pane('p2', P)] });
    const plan = ok(planOpen(ws, false, 'p2', P2, undefined));
    const next = applyPlan(ws, plan.actions);
    const added = panesOf(next.layout.root).find((p) => p.id === plan.pane) as Pane;
    expect(added.panel).toBe(P2);
    expect(ids(next)).toEqual(['p1', 'p2', plan.pane].sort());
    expect(visiblePanes(next).map((p) => p.id)).toContain('p2');
    expect(next.focus).toBe(plan.pane);
  });
  it('a tool panel is bound to the agent it names', () => {
    const ws = wsOf(pane('p1', P));
    const plan = ok(planOpen(ws, false, 'p1', P2, { agent: 'a' }));
    const next = applyPlan(ws, plan.actions);
    expect(bindOf(panesOf(next.layout.root).find((p) => p.id === plan.pane) as Pane)).toBe('a');
  });
  it('a pane already showing that panel with that binding comes to the front instead, out of a maximized pane', () => {
    const tabs: LayoutNode = { type: 'tabs', active: 0, children: [pane('p2', 'agent', { agent: 'b' }), pane('p3', P2, { agent: 'a' })] };
    const ws = wsOf({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', P), tabs] }, { zoom: 'p1' });
    const plan = ok(planOpen(ws, false, 'p1', P2, { agent: 'a' }));
    const next = applyPlan(ws, plan.actions);
    expect(plan.pane).toBe('p3');
    expect(ids(next)).toEqual(['p1', 'p2', 'p3']);
    expect(next.zoom).toBeUndefined();
    expect(visiblePanes(next).map((p) => p.id).sort()).toEqual(['p1', 'p3']);
    // Another binding is another pane.
    const other = ok(planOpen(ws, false, 'p1', P2, { agent: 'b' }));
    expect(other.pane).not.toBe('p3');
  });
  it('never brings a tab over the plugin\'s own pane: a new pane beside it instead', () => {
    const ws = wsOf({ type: 'tabs', active: 0, children: [pane('p1', P), pane('p2', P2)] });
    const plan = ok(planOpen(ws, false, 'p1', P2, undefined));
    expect(plan.pane).not.toBe('p2');
    const next = applyPlan(ws, plan.actions);
    expect(visiblePanes(next).map((p) => p.id)).toContain('p1');
  });
  it('a full layout answers no-room and nothing changes; a narrow window moves nothing', () => {
    let ws = wsOf(pane('p1', P));
    for (let i = 0; i < MAX_PANES * 2; i++) ws = reduce(ws, { type: 'split', pane: ws.focus as string, direction: i % 2 ? 'row' : 'column' });
    expect(planOpen(ws, false, 'p1', P2, undefined)).toEqual({ ok: false, error: 'no-room' });
    expect(planOpen(wsOf(pane('p1', P)), true, 'p1', P2, undefined)).toEqual({ ok: false, error: 'no-room' });
  });
  it('a pane that is not in the layout opens nothing', () => {
    expect(planOpen(wsOf(pane('p1', P)), false, 'gone', P2, undefined)).toEqual({ ok: false, error: 'unavailable' });
  });
});

describe('agent.focus (B4)', () => {
  it('a pane that follows the selection shows it: the window selects the agent and focuses that pane', () => {
    const ws = wsOf({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', P), pane('p2', 'agent', { follow: 'selection' })] });
    const plan = ok(planFocus(ws, false, 'p1', 'a'));
    expect(plan).toMatchObject({ pane: 'p2', select: 'a' });
    expect(ids(applyPlan(ws, plan.actions))).toEqual(['p1', 'p2']);
  });
  it('otherwise the pane that shows it comes to the front, and no pane closes (selecting it in the list would close it)', () => {
    const tabs: LayoutNode = { type: 'tabs', active: 0, children: [pane('p2', 'agent', { agent: 'b' }), pane('p3', 'agent', { agent: 'a' })] };
    const ws = wsOf({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', P), tabs] }, { focus: 'p3' });
    const plan = ok(planFocus(ws, false, 'p1', 'a'));
    expect(plan.pane).toBe('p3');
    expect(plan.select).toBeUndefined();
    const next = applyPlan(ws, plan.actions);
    expect(ids(next)).toEqual(['p1', 'p2', 'p3']);
    expect(visiblePanes(next).map((p) => p.id).sort()).toEqual(['p1', 'p3']);
  });
  it('otherwise it opens in a new pane beside the plugin\'s, never as a tab over it', () => {
    const ws = wsOf({ type: 'tabs', active: 0, children: [pane('p1', P), pane('p2', 'agent', { agent: 'a' })] });
    const plan = ok(planFocus(ws, false, 'p1', 'a'));
    expect(plan.pane).not.toBe('p2');
    const next = applyPlan(ws, plan.actions);
    expect(bindOf(panesOf(next.layout.root).find((p) => p.id === plan.pane) as Pane)).toBe('a');
    expect(visiblePanes(next).map((p) => p.id)).toContain('p1');
    expect(ids(next)).toContain('p2');
  });
  it('the plugin\'s own pane following the selection is not used, and narrow or full answers no-room', () => {
    const own = wsOf(pane('p1', P, { follow: 'selection' }));
    expect(ok(planFocus(own, false, 'p1', 'a')).select).toBeUndefined();
    expect(planFocus(own, true, 'p1', 'a')).toEqual({ ok: false, error: 'no-room' });
    let ws = wsOf(pane('p1', P));
    for (let i = 0; i < MAX_PANES * 2; i++) ws = reduce(ws, { type: 'split', pane: ws.focus as string, direction: i % 2 ? 'row' : 'column' });
    expect(planFocus(ws, false, 'p1', 'a')).toEqual({ ok: false, error: 'no-room' });
  });
});
