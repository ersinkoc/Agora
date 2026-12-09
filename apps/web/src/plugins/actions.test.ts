import { describe, expect, it } from 'vitest';
import { type Workspace, reduce, visiblePanes, workspaceOf } from '../layout/engine';
import { type Layout, type LayoutNode, type Pane, MAX_PANES, MIN_RATIO, bindOf, panesOf } from '../layout/tree';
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

// t-5282: a pane an action opens beside the plugin's gets a fair share of its row, not half of the plugin's own: in [plugin 0.35 |
// agent 0.65] split right gave the new pane 0.175, about 90 px of box at 1440 px, where a one-line prompt wrapped out of sight.
describe('a new pane beside the plugin\'s (t-5282)', () => {
  const row = (ratios: number[], children: Pane[]) => wsOf({ type: 'split', direction: 'row', ratios, children });
  const shares = (ws: Workspace) => {
    const root = ws.layout.root;
    if (root.type !== 'split') throw new Error('not a split');
    return Object.fromEntries(root.children.map((c, i) => [(c as Pane).id, root.ratios[i] as number]));
  };
  it('in a row, the agent brought forward gets 1/(n+1) of it, taken from every pane in proportion', () => {
    const ws = row([0.35, 0.65], [pane('p1', P), pane('p2', 'agent', { agent: 'a' })]);
    const plan = ok(planFocus(ws, false, 'p1', 'b'));
    const s = shares(applyPlan(ws, plan.actions));
    expect(s[plan.pane]).toBeCloseTo(1 / 3, 6);
    expect(s.p1).toBeCloseTo(0.35 * 2 / 3, 6);
    expect(s.p2).toBeCloseTo(0.65 * 2 / 3, 6);
    expect(Object.keys(s)).toEqual(['p1', plan.pane, 'p2']);
  });
  it('the same for a panel pane.open adds', () => {
    const ws = row([0.2, 0.4, 0.4], [pane('p1', P), pane('p2', 'agent', { agent: 'a' }), pane('p3', 'agent', { agent: 'b' })]);
    const plan = ok(planOpen(ws, false, 'p1', P2, undefined));
    const s = shares(applyPlan(ws, plan.actions));
    expect(s[plan.pane]).toBeCloseTo(1 / 4, 6);
    expect(s.p1).toBeCloseTo(0.15, 6);
    expect(s.p2).toBeCloseTo(0.3, 6);
  });
  it('a lone plugin pane is split in half, as before', () => {
    const ws = wsOf(pane('p1', P));
    const plan = ok(planFocus(ws, false, 'p1', 'b'));
    const s = shares(applyPlan(ws, plan.actions));
    expect(s.p1).toBeCloseTo(0.5, 6);
    expect(s[plan.pane]).toBeCloseTo(0.5, 6);
  });
  it('a plugin pane already wide keeps the plain split (its half is a fair share or more)', () => {
    const ws = row([0.8, 0.2], [pane('p1', P), pane('p2', 'agent', { agent: 'a' })]);
    const plan = ok(planFocus(ws, false, 'p1', 'b'));
    const s = shares(applyPlan(ws, plan.actions));
    expect(plan.actions).toHaveLength(1);
    expect(s[plan.pane]).toBeCloseTo(0.4, 6);
  });
  const many = (n: number) => row(Array.from({ length: n }, () => 1 / n), [pane('p1', P), ...Array.from({ length: n - 1 }, (_, i) => pane(`a${i}`, 'agent', { agent: `x${i}` }))]);
  it('a crowded row (5 panes, about 1280 px) still gives the new pane its fair share, at least the smallest the layout allows', () => {
    const ws = many(5);
    const plan = ok(planFocus(ws, false, 'p1', 'b'));
    const s = shares(applyPlan(ws, plan.actions));
    expect(s[plan.pane]).toBeCloseTo(1 / 6, 6);
    expect(Math.min(...Object.values(s))).toBeGreaterThanOrEqual(MIN_RATIO - 1e-9);
  });
  it('a row too crowded for the smallest share gets the new pane as a tab beside the plugin\'s, never over it', () => {
    const ws = many(11);
    const plan = ok(planFocus(ws, false, 'p1', 'b'));
    const after = applyPlan(ws, plan.actions);
    const root = after.layout.root;
    if (root.type !== 'split') throw new Error('not a split');
    expect(root.children).toHaveLength(11);
    for (const r of root.ratios) expect(r).toBeCloseTo(1 / 11, 6);
    const group = root.children[1];
    expect(group?.type).toBe('tabs');
    expect(group?.type === 'tabs' && group.children.map((c) => c.id)).toEqual(['a0', plan.pane]);
    expect(root.children[0]).toMatchObject({ type: 'pane', id: 'p1' });
    expect(after.focus).toBe(plan.pane);
  });
});
