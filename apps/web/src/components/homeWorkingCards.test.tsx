// @vitest-environment jsdom
// ADR-0024 Amendment D, move 4 (t-12121; docs/ux/mockups/2026-12-nightfall/home-*.png): Home's Working list is cards. Each shows the agent
// (avatar in its state's ring, and name), its machine · project, what it does now on one mono line, its model · effort, and its state's
// word with how long it has worked; the signs
// that warn stay. Decision 9: the other groups ("Stopped or idle") keep today's short cards. A progress line only while the agent
// reports a plan (t-12306, ADR-0161 Amendment A): nothing is invented.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { AgentTile } from './AgentTile';
import { FleetConsole } from './FleetConsole';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = Date.now();
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `codex · ${id}`, accent: 'var(--agent-teal)', kind: 'codex', machine: 'Build server', machineId: 'n1', workspace: '/w/api-tests', project: 'api-tests',
    projectId: 'id:api', state: 'working', preview: '', since: NOW - 12 * 60_000, model: 'gpt-6', effort: 'medium',
    activity: { path: '', tool: '', step: 'Running 128 tests', cut: false, sinceMs: NOW - 5000 }, ...over } as AgentTileModel);
const machines = [{ id: 'n1', name: 'Build server', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: NOW }] as MachineModel[];

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const card = (a: AgentTileModel, over: { stale?: boolean } = {}) => {
  act(() => root.render(<AgentTile agent={a} context={{ group: 'project', now: NOW, working: true, ...over }} />));
  return host.querySelector('[data-working-card]') as HTMLElement;
};

describe('Home card identity', () => {
  it.each([true, false])('keeps the number separate from the truncated name (working=%s)', (working) => {
    const machine = 'Istanbul-Production-Quality-Assurance-Workstation';
    const name = 'Quality assurance for the desktop application';
    const number = { text: machine + ' #40', full: 'n1/agent-40' };
    act(() => root.render(<AgentTile agent={agent(number.full, { name, machine })}
      context={{ group: 'project', now: NOW, short: true, working, number }} />));
    const label = host.querySelector('.tile__name');
    expect(label?.textContent).toBe(name);
    expect(label?.getAttribute('title')).toBe(name);
    const mark = host.querySelector('[data-agent-number]');
    expect(mark?.getAttribute('title')).toBe(number.full);
    expect(mark?.querySelector('[aria-hidden]')?.lastElementChild?.textContent).toBe(' #40');
    if (!working) expect(host.querySelector('.tile__where')?.textContent).toBe(machine);
  });
});

describe("Home's Working card", () => {
  it('shows who, where, what it does now, its model · effort and how long it has worked', () => {
    const c = card(agent('teal'));
    expect(c.querySelector('.tile__name')?.textContent).toBe('codex · teal');
    expect(c.querySelector('.tile__sub')?.textContent).toBe('Build server · api-tests');
    expect(c.querySelector('.tile__activity')?.textContent).toContain('Running 128 tests');
    expect(c.querySelector('.tile__brain')?.textContent).toBe('gpt-6 · medium');
    // Decision 6: the state's word stays, quiet, beside how long (no pill).
    expect(c.querySelector('.tile__when')?.textContent).toBe('Working · 12 min');
    expect(c.getAttribute('aria-label')).toContain('Working');
    expect(c.querySelector('.kit-pill, .status-pill')).toBeNull();
    // The kind's mark on its tile in its state's large ring (from 32 px the ring stays).
    expect(c.querySelector('.tile__head--work > .state-ring.state-ring--l[data-ring="working"] > .kit-avatar')).not.toBeNull();
    // A screen reader hears what is drawn after the name: the line, then model · effort and the state with its time.
    const said = (c.getAttribute('aria-describedby') ?? '').split(' ').map((id) => document.getElementById(id)?.textContent).join(' | ');
    expect(said).toBe('Running 128 tests | gpt-6 · medium | Working · 12 min');
  });

  it('invents nothing: no line, model or time it does not have, and no progress line without a plan', () => {
    const c = card(agent('sky', { activity: undefined, model: '', effort: '', since: undefined }));
    expect(c.querySelector('.tile__activity')).toBeNull();
    expect(c.querySelector('.tile__brain')?.textContent).toBe('');
    expect(c.querySelector('.tile__when')?.textContent).toBe('Working');
    expect(c.getAttribute('aria-describedby')?.split(' ').length).toBe(1);
    expect(c.querySelector('.tile__plan')).toBeNull();
  });

  it('draws the plan it reports as a line with "2 of 5" beside it, said to a screen reader', () => {
    const c = card(agent('teal', { plan: { done: 2, total: 5 } }));
    expect(c.querySelector('.tile__plan-count')?.textContent).toBe('2 of 5');
    expect((c.querySelector('.tile__plan-done') as HTMLElement).style.width).toBe('40%');
    const said = (c.getAttribute('aria-describedby') ?? '').split(' ').map((id) => document.getElementById(id)).map((e) => e?.getAttribute('aria-label') ?? e?.textContent);
    expect(said[1]).toBe('Plan: 2 of 5 steps done');
    act(() => setLanguage('tr'));
    expect(card(agent('teal', { plan: { done: 0, total: 3 } })).querySelector('.tile__plan-count')?.textContent).toBe('0 / 3');
  });

  it('draws no plan for an agent that does not work', () => {
    expect(card(agent('teal', { state: 'needs-you', plan: { done: 2, total: 5 } })).querySelector('.tile__plan')).toBeNull();
    expect(card(agent('teal', { closed: true, plan: { done: 2, total: 5 } })).querySelector('.tile__plan')).toBeNull();
  });

  it('gives no "for how long" while the link is not live (the state is as last known)', () => {
    expect(card(agent('teal'), { stale: true }).querySelector('.tile__when')?.textContent).toBe('Working');
  });

  it('keeps the sign that it acts without asking', () => {
    const c = card(agent('teal', { skipsPermissions: true }));
    expect(c.querySelector('.tile__signs')?.children.length).toBeGreaterThan(0);
    expect(c.getAttribute('aria-label')).toContain('Runs without asking');
  });
});

describe("Home's Overview groups", () => {
  it('draws the Working group as Working cards and keeps the short cards under Stopped or idle', () => {
    const fleet = [agent('teal'), agent('slate', { state: 'idle', activity: undefined })];
    act(() => root.render(<FleetConsole framed fleet={fleet} machines={machines} approvals={[]} link="live" now={NOW} onOpen={() => {}} />));
    const cards = [...host.querySelectorAll('[data-working-card]')];
    expect(cards.map((c) => c.querySelector('.tile__name')?.textContent)).toEqual(['codex · teal']);
    expect(host.querySelector('.tile--short .tile__name')?.textContent).toBe('codex · slate');
    expect(host.querySelector('.fleet-grid--work')).not.toBeNull();
  });
});
