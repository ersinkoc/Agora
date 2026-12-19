// @vitest-environment jsdom
// t-4241 (UI round 3, R3-4): Home in the window shell, as the frame draws it (docs/ux/mockups/2026-12-shell/notes-199.md, "Home"): the
// first request as one card with Allow and "N more in Needs you", then the agents as cards. No stat tiles that repeat the status bar and
// the request card, and no Group by control (it is the Agents list's).
// The old frame's Home (no `framed`) keeps its tiles and its control.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { saveGroupBy } from '../net/fleetPrefs';
import type { ApprovalModel, MachineModel } from '../net/view';
import { FleetConsole } from './FleetConsole';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = Date.now();
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'Laptop', machineId: 'n1', workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', state: 'working', preview: '', ...over });
const ask = (id: string, agentId: string): ApprovalModel =>
  ({ id, node: 'n1', localId: id, agentId, agentName: '', machineName: 'Laptop', action: 'run_command', detail: 'npm test', expiresAtMs: 0 }) as ApprovalModel;
const machines = [{ id: 'n1', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: NOW }] as MachineModel[];
const fleet = [
  agent('a', { state: 'needs-you' }), agent('b'), agent('c', { state: 'idle', project: 'docs', projectId: 'id:docs', workspace: '/w/docs' }),
  agent('d', { state: 'needs-you' }),
];
const approvals = [ask('q1', 'n1/a'), ask('q2', 'n1/d')].map((x, i) => ({ ...x, agentId: fleet[i === 0 ? 0 : 3]!.id }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const draw = (framed: boolean, list = fleet) => act(() => root.render(<FleetConsole framed={framed} fleet={list} machines={machines} approvals={approvals} link="live" now={NOW}
  onOpen={() => {}} onResolve={() => {}} onMore={framed ? () => {} : undefined} />));

describe("the shell's Home", () => {
  it('has no stat tiles and no Group by control, whatever the list is grouped by', () => {
    saveGroupBy('machine');
    draw(true);
    expect(host.querySelector('.fleet-summary')).toBeNull();
    expect(host.querySelector('.kit-stat')).toBeNull();
    expect(host.querySelector('[role=radiogroup]')).toBeNull();
  });

  it('leaves the calm state to the sidebar in the shell and keeps it in standalone Home', () => {
    const active = [agent('active')];
    const show = (framed: boolean) => act(() => root.render(<FleetConsole framed={framed} fleet={active} machines={machines}
      approvals={[]} link="live" now={NOW} onOpen={() => {}} />));
    show(true);
    expect(host.querySelector('.fleet-attention')).toBeNull();
    show(false);
    expect(host.querySelector('.fleet-calm')?.textContent).toBe(t('attention-empty'));
  });

  // t-4358 (UI round 4, R4-2; the round 3 close audit, gap 2): the frame's Home.
  it('says under its head how many agents work on how many machines and how many need you', () => {
    draw(true);
    const head = host.querySelector('[data-home-head]') as HTMLElement;
    expect(head.querySelector('h2')?.textContent).toBe('Home');
    expect(head.textContent).toContain('4 agents on 1 machine · 2 need you');
  });

  it('draws the agents as short cards under state headings (ADR-0024 Amendment B, K6; Needs you apart since t-11053), each naming its machine and project', () => {
    draw(true);
    expect([...host.querySelectorAll('.fleet-home-group__title')].map((h) => h.textContent)).toEqual(['Needs you2', 'Working1', 'Stopped or idle1']);
    expect(host.querySelectorAll('.fleet-grid')).toHaveLength(3);
    for (const g of host.querySelectorAll('.fleet-grid')) expect(g.classList.contains('fleet-grid--home')).toBe(true);
    expect(host.querySelector('.fleet-group__head')).toBeNull();
    const section = host.querySelector('.fleet-home-group') as HTMLElement;
    expect(section.getAttribute('aria-labelledby')).toBe(section.querySelector('h3')?.id);
    const tiles = [...host.querySelectorAll<HTMLElement>('.fleet-grid .tile')];
    expect(tiles).toHaveLength(4);
    const c = tiles.find((x) => x.textContent?.includes('claude · c')) as HTMLElement;
    expect([...c.querySelectorAll('.kit-tag')].map((x) => x.textContent)).toEqual(['Laptop', 'docs']);
    // Short: one line of what it does (no inset well), no time, branch, model or changed files.
    expect(c.querySelector('.tile__when')).toBeNull();
    expect(c.classList.contains('tile--short')).toBe(true);
  });

  it("offers Review beside Deny and Allow on Home's request card", () => {
    draw(true);
    expect([...host.querySelectorAll('.fleet-ask button')].map((b) => b.textContent)).toEqual(['Review', 'Deny', 'Allow']);
  });

  it('shows the first request as one card with Allow, and how many more wait in Needs you', () => {
    draw(true);
    expect(host.querySelectorAll('.fleet-ask')).toHaveLength(1);
    expect([...host.querySelectorAll('.fleet-ask button')].some((b) => b.textContent === 'Allow')).toBe(true);
    expect([...host.querySelectorAll('button')].some((b) => b.textContent === '1 more in Needs you')).toBe(true);
  });

  // t-4419 (UI round 5, R5-2; the round 4 close audit, gap 2): nothing between the head and the request, nor between it and the grid.
  it('has no heading or jump hint over the request, and no error chip or model select over the grid', () => {
    const mixed = [...fleet, agent('e', { state: 'finished', closed: true, exitCode: 2, provider: 'openai', model: 'gpt-6' }), agent('f', { provider: 'anthropic', model: 'opus' })];
    draw(true, mixed);
    const h = host.querySelector('#fleet-attention-h') as HTMLElement;
    expect(h.closest('.sr-only')).not.toBeNull();
    expect(host.querySelector('.fleet-hint')).toBeNull();
    expect(host.querySelector('[data-home-failed]')).toBeNull();
    expect(host.querySelector('select')).toBeNull();
    expect(host.querySelector('.fleet-tools')).toBeNull();
    expect(host.querySelectorAll('.fleet-grid .tile__name').length).toBe(6);
  });

  it('offers Review and Deny on a request with something to read, and Allow only where it is read whole', () => {
    const edit = { ...approvals[0]!, action: 'Edit', detail: JSON.stringify({ file_path: 'src/auth.rs', old_string: 'a', new_string: 'b' }) };
    const opened: string[] = [];
    const answered: boolean[] = [];
    act(() => root.render(<FleetConsole framed fleet={fleet} machines={machines} approvals={[edit]} link="live" now={NOW}
      onOpen={(id) => opened.push(id)} onResolve={(_, ok) => { answered.push(ok); }} onMore={() => {}} />));
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('.fleet-ask button')];
    expect(buttons.map((b) => b.textContent)).toEqual(['Review', 'Deny']);
    act(() => buttons[0]!.click());
    expect(opened).toEqual([fleet[0]!.id]);
  });
});

describe("the shell's Home and a low disk", () => {
  const GB = 1024 ** 3;
  const low = [{ ...machines[0]!, machine: { cpuCount: 4, cpuBusy: 0, memTotal: 8 * GB, memAvailable: 4 * GB, workspaces: 0, atMs: NOW,
    disks: [{ mount: '/', total: 80 * GB, free: 2 * GB, data: true, workspaces: true }] } }] as MachineModel[];
  it('says it as one quiet line below the agents, not as a card before the request (gap audit item 6)', () => {
    act(() => root.render(<FleetConsole framed fleet={fleet} machines={low} approvals={approvals} link="live" now={NOW} onOpen={() => {}} onResolve={() => {}} onMore={() => {}} />));
    expect(host.querySelector('[data-disk-alerts]')).toBeNull();
    const line = host.querySelector('[data-disk-line]') as HTMLElement;
    expect(line.tagName).toBe('P');
    expect(line.textContent).toContain('A disk is running low');
    expect(line.querySelector('a[href="#/machines/n1"]')?.textContent).toBe('Laptop');
    expect(line.title).toMatch(/^Agora removes the workspaces/);
    // After the agents: the request card and the groups come first in the page's order.
    const order = [...host.querySelectorAll('.fleet-ask, .fleet-groups, [data-disk-line]')].map((el) => el.matches('[data-disk-line]') ? 'disk' : el.matches('.fleet-ask') ? 'ask' : 'agents');
    expect(order).toEqual(['ask', 'agents', 'disk']);
  });
  it('keeps the card above the request in the old frame', () => {
    act(() => root.render(<FleetConsole fleet={fleet} machines={low} approvals={approvals} link="live" now={NOW} onOpen={() => {}} onResolve={() => {}} />));
    expect(host.querySelector('[data-disk-alerts]')).not.toBeNull();
    expect(host.querySelector('[data-disk-line]')).toBeNull();
  });
});

describe("the old frame's Home", () => {
  it('keeps its stat tiles and its Group by control', () => {
    draw(false);
    expect(host.querySelector('.fleet-summary')).not.toBeNull();
    expect(host.querySelector('[role=radiogroup]')).not.toBeNull();
  });
});
