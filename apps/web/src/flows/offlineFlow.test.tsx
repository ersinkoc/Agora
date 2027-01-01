// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot, machines, shown, type BoardModel, type View } from '../net/view';
import { flowCommandRefusal, liveFlowSource, type FlowCommandExpected } from '../net/flowLive';
import { flowEnds } from '../net/flowEnds';
import { teamKey } from '../net/team';
import { useProjectViews } from '../shell/projectViews';
import { FlowPage } from './FlowPage';
import { FlowCardStep, FlowRunLine } from './FlowBoard';
import { FlowContext, type FlowEnableRequest, type FlowSource } from './flowSource';
import { DEMO_TEAM } from './flowDemo';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const P = 'github.com/example/offline-flow';
const N = 'laptop';
const KEY = teamKey(P, N);
const SHA = new Uint8Array(32).fill(7);
const HEX = '07'.repeat(32);
const NOW = 1_800_000_000_000;
const bytes = new TextEncoder().encode(LEAD_DEV_REVIEW_TOML);
const run = { name: 'lead-dev-review', sha: HEX, stepId: 'tests', state: 'running' as const, loopCount: 0 };
const board: BoardModel = {
  projectId: P, project: 'Offline flow', writer: { id: N, name: 'Laptop' }, reviewEnabled: true,
  folders: [{ nodeId: N, machine: 'Laptop', path: '/project' }], leases: [],
  tasks: [{ id: 'card-1', taskId: 't-1', title: 'Keep labels', status: 'claimed', owner: 'Builder', flowRun: run }],
};
function view(statement = true): View {
  return fromSnapshot({
    nodes: [{ nodeId: N, hostname: 'Laptop', online: true, capabilities: { names: ['flow.v1', 'flow.give.v1'] } }],
    flows: [{ localBoardNodeId: N, change: {
      projectId: P, name: 'lead-dev-review', flowSha256: SHA, state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 3,
      ...(statement ? { statement: { projectId: P, name: 'lead-dev-review', flow: bytes,
        bindings: [{ slot: 'developer', role: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER }, { slot: 'reviewer', role: agora.v1.TeamRole.TEAM_ROLE_REVIEWER }], teamVersion: 3,
        issuedAtMs: NOW - 1000, expiresAtMs: NOW + 1000, budget: { tasks: 4, stepsPerTask: 50, checksPerHour: 6 } } } : {}),
    } }],
  });
}
function down(v: View) {
  applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeLink', nodeLink: { nodeId: N, generation: 1, up: false } });
}
function source(v: View, over: Partial<FlowSource> = {}): FlowSource {
  const visible = shown(v);
  return { ...liveFlowSource({ boards: [board], changes: visible.flows, machines: machines(visible), agents: [], owner: true,
    hubCapabilities: [], version: v.pos, send: vi.fn(async () => {}), sign: vi.fn(async () => ({})),
  }), now: NOW, ...over };
}
function actualRefusal(v: View, boards: readonly BoardModel[] = [board], sameSession = true) {
  return (key: string, expected?: FlowCommandExpected) => flowCommandRefusal({ view: shown(v), boards, linkLive: true, owner: true, sameSession }, key, expected);
}
function Screen({ value, phone = false }: { value: FlowSource; phone?: boolean }) {
  return <FlowContext.Provider value={value}><Page phone={phone} /></FlowContext.Provider>;
}
function Page({ phone }: { phone: boolean }) {
  const tabs = useProjectViews(board);
  return <><output data-test-tabs>{tabs.join(',')}</output><FlowPage board={board} phone={phone} />
    <FlowRunLine flowKey={KEY} run={run} /><FlowCardStep flowKey={KEY} run={run} /></>;
}
let host: HTMLDivElement;
let root: Root;
const q = <E extends Element = HTMLElement>(selector: string) => document.querySelector<E>(selector);
const render = (value: FlowSource, phone = false) => act(() => root.render(<Screen value={value} phone={phone} />));
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; setLanguage('en'); });

describe('the last flow information while its own machine is away (t-18771)', () => {
  it.each(['en', 'tr'])('keeps the tab and named step, marks them last known and closes actions (%s)', language => {
    setLanguage(language);
    const v = view(); render(source(v));
    expect(q('[data-test-tabs]')?.textContent).toContain('flow');
    down(v); render(source(v), true);
    expect(q('[data-test-tabs]')?.textContent).toContain('flow');
    expect(q('[data-flow-page]')).not.toBeNull();
    expect(q('[data-flow-last-known]')?.textContent).toContain(t('flow-last-known'));
    expect(q('[data-flow-run="tests"]')?.textContent).toContain('cargo test');
    expect(q('[data-flow-card-step]')?.textContent).toBe(t('flow-last-known-step', { step: language === 'en' ? '4 · Check: cargo test' : '4 · Denetim: cargo test' }));
    expect(document.querySelectorAll('[data-flow-stop]')).toHaveLength(0);
    for (const button of document.querySelectorAll<HTMLButtonElement>('[data-flow-setup-open]')) expect(button.disabled).toBe(true);
    expect(flowEnds(source(v), [board], NOW + 2 * 3_600_000).ends).toEqual([]);
  });

  it('keeps last known until reconnect capabilities arrive, while an online older machine keeps its old behavior', () => {
    const v = view(); down(v); render(source(v));
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW + 1, body: 'nodeLink', nodeLink: { nodeId: N, generation: 2, up: true } });
    render(source(v));
    expect(q('[data-test-tabs]')?.textContent).toContain('flow');
    expect(q('[data-flow-last-known]')).not.toBeNull();
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW + 2, body: 'nodeCapabilitiesChanged',
      nodeCapabilitiesChanged: { nodeId: N, generation: 2, capabilities: { names: [] } } });
    render(source(v));
    expect(q('[data-test-tabs]')?.textContent).not.toContain('flow');
    expect(q('[data-flow-page]')).toBeNull();
  });

  it('uses only the fresh scoped snapshot and never invents a step from a raw id', () => {
    const scoped = view(false); down(scoped); render(source(scoped, { owner: () => false }));
    expect(q('[data-flow-page]')).not.toBeNull();
    expect(q('[data-flow-page]')?.textContent).toContain(t('flow-steps-unknown'));
    expect(q('[data-flow-run="tests"]')?.textContent).not.toContain('tests');
    expect(q('[data-flow-card-step]')).toBeNull();
    expect(q('[data-flow-setup-open]')).toBeNull();
    const fresh = fromSnapshot({ nodes: [{ nodeId: N, online: false }] });
    render(liveFlowSource({ boards: [], changes: fresh.flows, machines: machines(fresh), agents: [], owner: false, hubCapabilities: [], version: 0 }));
    expect(q('[data-flow-page]')).toBeNull();
  });

  it('leaves a forgotten machine and its flow out, without removing a shared flow of the same project', () => {
    const v = view(); down(v);
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: 'shared-flow', flowSha256: new Uint8Array(32).fill(8), state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 4,
    } });
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeForgotten', nodeForgotten: { nodeId: N } });
    const visible = shown(v);
    expect(visible.flows?.has(KEY)).toBe(false);
    expect(visible.flows?.has(P)).toBe(true);
    render(source(v));
    expect(q('[data-flow-page]')).toBeNull();
  });

  it('refuses flow commands at the action boundary while offline, including direct callers', async () => {
    const v = view(); down(v);
    const send = vi.fn(async () => {});
    const sign = vi.fn(async () => ({}));
    const s = liveFlowSource({ boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: v.pos, send, sign });
    await expect(s.stop!(KEY, HEX)).rejects.toBeDefined();
    await expect(s.enable!(KEY, { text: bytes, name: 'lead-dev-review', bindings: [], limits: { tasks: 4, stepsPerTask: 50, checksPerHour: 6 },
      hours: 1, includeSkipPermissions: false })).rejects.toBeDefined();
    expect(send).not.toHaveBeenCalled(); expect(sign).not.toHaveBeenCalled();
  });

  it('rechecks the current View after a signature finishes and sends nothing if the machine went away meanwhile', async () => {
    const v = view();
    const send = vi.fn(async () => {});
    let finish!: (value: agora.v1.FlowEnable.$Properties) => void;
    const sign = vi.fn(() => new Promise<agora.v1.FlowEnable.$Properties>(resolve => { finish = resolve; }));
    const input = { boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: 0, send, sign, currentRefusal: actualRefusal(v) };
    const s = liveFlowSource(input);
    const pending = s.enable!(KEY, { text: bytes, name: run.name, bindings: [], limits: { tasks: 4, stepsPerTask: 50, checksPerHour: 6 },
      hours: 1, includeSkipPermissions: false });
    expect(sign).toHaveBeenCalledOnce();
    down(v); finish({});
    await expect(pending).rejects.toBe('flow-machine-offline');
    expect(send).not.toHaveBeenCalled();
  });

  it('leaves a shared board writable when one of its machines is away', async () => {
    const v = view(); down(v);
    const send = vi.fn(async (_request: unknown) => {});
    const shared = { ...board, writer: undefined, shared: true };
    const s = liveFlowSource({ boards: [shared], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: ['flow.v1'], version: 0, send });
    expect(s.offered(P)).toBe(true);
    await s.stop!(P, HEX);
    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0]?.[0]).toMatchObject({ node: '' });
  });

  it('stops a flow beside the latest using the same current-View check as App', async () => {
    const v = view();
    applyEvent(v, v.pos + 1, { producerId: N, atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: 'another-flow', flowSha256: new Uint8Array(32).fill(8), state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 4,
    } });
    expect(v.flows?.get(KEY)?.beside?.some(f => f.sha === HEX)).toBe(true);
    const send = vi.fn(async (_request: unknown) => {});
    const s = liveFlowSource({ boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: 0, send, currentRefusal: actualRefusal(v) });
    await s.stop!(KEY, HEX);
    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0]?.[0]).toMatchObject({ node: N, body: { flowStop: { flowSha256: SHA } } });
  });

  it('stops a flow known only from its cards using the same current-View check as App', async () => {
    const v = view(); v.flows?.clear();
    const send = vi.fn(async (_request: unknown) => {});
    const s = liveFlowSource({ boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: 0, send, currentRefusal: actualRefusal(v) });
    expect(s.flow(KEY)?.known).toBe('runs');
    await s.stop!(KEY, HEX);
    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0]?.[0]).toMatchObject({ node: N, body: { flowStop: { flowSha256: SHA } } });
  });

  it('keeps an ended flow that the person dismissed out of the offline tab', () => {
    const v = view();
    applyEvent(v, v.pos + 1, { producerId: N, atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: run.name, flowSha256: SHA, state: agora.v1.FlowState.FLOW_STATE_STOPPED, teamVersion: 3,
    } });
    down(v);
    const ended = v.flows!.get(KEY)!;
    const s = liveFlowSource({ boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: 0, dismissed: new Map([[KEY, `${ended.sha}:${ended.atMs}`]]) });
    expect(s.flow(KEY)).toBeUndefined(); render(s);
    expect(q('[data-test-tabs]')?.textContent).not.toContain('flow');
    expect(q('[data-flow-page]')).toBeNull();
  });

  it('returns quietly from a refused role-start click, including a shared board after its session changed', () => {
    const v = view(); down(v);
    const startRole = vi.fn();
    const s = liveFlowSource({ boards: [board], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: [], version: 0, startRole, currentRefusal: actualRefusal(v) });
    expect(() => s.startRole!(KEY, 'developer')).not.toThrow();
    const shared = { ...board, writer: undefined, shared: true };
    const old = liveFlowSource({ boards: [shared], changes: v.flows, machines: machines(v), agents: [], owner: true,
      hubCapabilities: ['flow.v1'], version: 0, startRole, currentRefusal: actualRefusal(v, [shared], false) });
    expect(() => old.startRole!(P, 'developer')).not.toThrow();
    expect(startRole).not.toHaveBeenCalled();
  });
});

describe('an open draft on the machine that goes away', () => {
  it('does not call the persons own statement a conflicting change while its enable answer still waits', async () => {
    const v = view();
    let finish!: () => void;
    const enable = vi.fn((_key: string, _request: FlowEnableRequest) => new Promise<void>(resolve => { finish = resolve; }));
    const running = () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map(r => r.agent ? { ...r, agent: { ...r.agent, running: true } } : r) });
    const draw = () => render(source(v, { enable, team: running }));
    draw();
    await act(async () => { q<HTMLButtonElement>('[data-flow-setup-open]')!.click(); });
    for (let i = 0; i < 100 && !q('[data-flow-start]'); i++) await act(async () => { await new Promise(resolve => setTimeout(resolve, 10)); });
    await act(async () => { q<HTMLButtonElement>('[data-flow-start]')!.click(); });
    for (let i = 0; i < 100 && !q<HTMLButtonElement>('[data-flow-sign-go]:enabled'); i++) await act(async () => { await new Promise(resolve => setTimeout(resolve, 10)); });
    await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); });
    expect(enable).toHaveBeenCalledOnce();
    const request = enable.mock.calls[0]![1];
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', request.text as BufferSource));
    applyEvent(v, v.pos + 1, { producerId: N, atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: request.name, flowSha256: digest, state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 4,
      statement: { projectId: P, name: request.name, flow: request.text, teamVersion: 4, bindings: [], budget: request.limits,
        issuedAtMs: request.issuedAtMs, expiresAtMs: (request.issuedAtMs ?? NOW) + request.hours * 3_600_000 },
    } });
    draw();
    expect(q('[data-flow-sign-confirm]')).not.toBeNull();
    expect(q('[data-flow-sign-confirm] [data-flow-sign-held]')).toBeNull();
    expect(enable).toHaveBeenCalledOnce();
    await act(async () => { finish(); });
  }, 15_000);

  it('keeps its words, blocks keyboard activation and never sends itself on reconnect', async () => {
    const v = view();
    const enable = vi.fn(async () => {});
    const running = () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map(r => r.agent ? { ...r, agent: { ...r.agent, running: true } } : r) });
    const draw = () => render(source(v, { enable, team: running }));
    draw();
    await act(async () => {
      q<HTMLButtonElement>('[data-flow-setup-open]')!.click();
      for (let i = 0; i < 100 && !q('[data-flow-setup]'); i++) await new Promise(resolve => setTimeout(resolve, 10));
    });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const field = q<HTMLTextAreaElement>('[data-flow-text]')!;
    const words = field.value.replace('name = "lead-dev-review"', 'name = "keep-my-draft"');
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, words);
      field.dispatchEvent(new Event('input', { bubbles: true }));
    });
    down(v); draw();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(words);
    const start = q<HTMLButtonElement>('[data-flow-start]')!;
    expect(start.disabled).toBe(true);
    act(() => { start.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); start.click(); });
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    expect(enable).not.toHaveBeenCalled();
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeLink', nodeLink: { nodeId: N, generation: 2, up: true } });
    draw();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(words);
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeCapabilitiesChanged',
      nodeCapabilitiesChanged: { nodeId: N, generation: 2, capabilities: { names: ['flow.v1', 'flow.give.v1'] } } });
    draw();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(words);
    expect(enable).not.toHaveBeenCalled();
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    applyEvent(v, v.pos + 1, { producerId: N, atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: run.name, flowSha256: new Uint8Array(32).fill(8), state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 4,
      statement: { projectId: P, name: run.name, flow: bytes, teamVersion: 4, bindings: [], issuedAtMs: NOW, expiresAtMs: NOW + 1000 },
    } });
    draw();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(words);
    expect(q('[data-flow-changed-elsewhere]')).not.toBeNull();
    expect(enable).not.toHaveBeenCalled();
  }, 15_000);

  it('blocks keyboard confirmation in an already-open signing window after the machine disconnects', async () => {
    const v = view();
    const enable = vi.fn(async () => {});
    const running = () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map(r => r.agent ? { ...r, agent: { ...r.agent, running: true } } : r) });
    const draw = () => render(source(v, { enable, team: running }));
    draw();
    await act(async () => {
      q<HTMLButtonElement>('[data-flow-setup-open]')!.click();
    });
    for (let i = 0; i < 100 && !q('[data-flow-start]'); i++) await act(async () => { await new Promise(resolve => setTimeout(resolve, 10)); });
    await act(async () => {
      q<HTMLButtonElement>('[data-flow-start]')!.click();
    });
    for (let i = 0; i < 100 && !q<HTMLButtonElement>('[data-flow-sign-go]:enabled'); i++) await act(async () => { await new Promise(resolve => setTimeout(resolve, 10)); });
    expect(q<HTMLButtonElement>('[data-flow-sign-go]')?.disabled).toBe(false);
    down(v); draw();
    const button = q<HTMLButtonElement>('[data-flow-sign-go]')!;
    expect(button.disabled).toBe(true);
    expect(q('[data-flow-sign-confirm] [data-flow-sign-held]')?.textContent).toBe(t('flow-machine-offline'));
    act(() => { button.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); button.click(); });
    expect(enable).not.toHaveBeenCalled();
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeLink', nodeLink: { nodeId: N, generation: 2, up: true } });
    applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, body: 'nodeCapabilitiesChanged',
      nodeCapabilitiesChanged: { nodeId: N, generation: 2, capabilities: { names: ['flow.v1', 'flow.give.v1'] } } });
    applyEvent(v, v.pos + 1, { producerId: N, atMs: NOW, body: 'flowChanged', flowChanged: {
      projectId: P, name: run.name, flowSha256: new Uint8Array(32).fill(8), state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 4,
    } });
    draw();
    expect(q('[data-flow-sign-confirm] [data-flow-sign-held]')?.textContent).toBe(t('flow-machine-changed'));
    expect(q<HTMLButtonElement>('[data-flow-sign-go]')?.disabled).toBe(true);
    expect(enable).not.toHaveBeenCalled();
  }, 15_000);
});
