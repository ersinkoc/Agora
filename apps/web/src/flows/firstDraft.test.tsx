// @vitest-environment jsdom
// t-18871: the draft of a project's first flow, and of a flow beside others, while the machine whose board it is goes away and comes back.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot, machines, shown, type BoardModel, type View } from '../net/view';
import { liveFlowSource } from '../net/flowLive';
import { teamKey } from '../net/team';
import { useProjectViews } from '../shell/projectViews';
import { FlowPage } from './FlowPage';
import { FlowContext, type FlowSource } from './flowSource';
import { DEMO_TEAM } from './flowDemo';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const P = 'github.com/example/first-flow';
const N = 'laptop';
const NOW = 1_800_000_000_000;
const CAPS = ['flow.v1', 'flow.give.v1', 'flow.many.v1'];
const board: BoardModel = { projectId: P, project: 'First flow', writer: { id: N, name: 'Laptop' }, reviewEnabled: true,
  folders: [{ nodeId: N, machine: 'Laptop', path: '/project' }], leases: [], tasks: [] };
let v: View;
let enable: ReturnType<typeof vi.fn>;
let host: HTMLDivElement;
let root: Root;
const q = <E extends Element = HTMLElement>(selector: string) => document.querySelector<E>(selector);
const event = (body: Record<string, unknown>) => applyEvent(v, v.pos + 1, { producerId: 'hub', atMs: NOW, ...body } as Parameters<typeof applyEvent>[2]);
const link = (up: boolean, generation: number) => event({ body: 'nodeLink', nodeLink: { nodeId: N, generation, up } });
const caps = (names: string[]) => event({ body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: N, generation: 2, capabilities: { names } } });
const running = (name: string, sha: number) => event({ body: 'flowChanged', producerId: N, flowChanged: { projectId: P, name, flowSha256: new Uint8Array(32).fill(sha),
  state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: 3,
  statement: { projectId: P, name, flow: new TextEncoder().encode(LEAD_DEV_REVIEW_TOML), teamVersion: 3, bindings: [], issuedAtMs: NOW, expiresAtMs: NOW + 1000 } } });
function Page() { return <><output data-test-tabs>{useProjectViews(board).join(',')}</output><FlowPage board={board} /></>; }
function draw() {
  const source = { ...liveFlowSource({ boards: [board], changes: shown(v).flows, machines: machines(shown(v)), agents: [], owner: true, hubCapabilities: [],
    version: v.pos, send: vi.fn(async () => {}), sign: vi.fn(async () => ({})) }), now: NOW, enable,
    team: () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) }) } as FlowSource;
  act(() => root.render(<FlowContext.Provider value={source}><Page /></FlowContext.Provider>));
}
/** Opens the draft with `button` and changes its words. */
async function draft(button: HTMLButtonElement): Promise<string> {
  await act(async () => { button.click(); });
  for (let i = 0; i < 100 && !q('[data-flow-edit-text]'); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
  const field = q<HTMLTextAreaElement>('[data-flow-text]')!;
  const words = field.value.replace('name = "lead-dev-review"', 'name = "my-words"');
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, words);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
  expect(words).toContain('my-words');
  return words;
}
const text = () => q<HTMLTextAreaElement>('[data-flow-text]')?.value;
const openers = () => [...document.querySelectorAll<HTMLButtonElement>('[data-flow-setup-open]')];

beforeEach(() => {
  setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  v = fromSnapshot({ nodes: [{ nodeId: N, hostname: 'Laptop', online: true, capabilities: { names: CAPS } }] });
  enable = vi.fn(async () => {});
});
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

describe('the draft of a first flow', () => {
  it('keeps its words while the machine is away and after it is back, and starts nothing by itself', async () => {
    draw();
    const words = await draft(openers()[0]!);
    link(false, 1); draw();
    expect(text()).toBe(words);
    expect(q('[data-test-tabs]')!.textContent).toContain('flow');
    expect(q('[data-flow-page]')!.getAttribute('data-flow-page')).toBe('none');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    expect(document.body.textContent).toContain(t('flow-draft-offline'));
    // In the part of the foot that stays in sight on the narrowest screens (flows.css), once.
    expect([...document.querySelectorAll('[data-flow-setup-reason]')].map((e) => [!!e.closest('.flow-setup__held'), e.textContent])).toEqual([[true, t('flow-draft-offline')]]);
    // No flow is known here, so none is spoken of.
    expect(document.body.textContent).not.toContain(t('flow-machine-offline'));
    act(() => q<HTMLButtonElement>('[data-flow-start]')!.click());
    link(true, 2); draw();
    expect(text()).toBe(words);
    expect(document.body.textContent).toContain(t('flow-draft-reconnecting'));
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    caps(CAPS); draw();
    expect(text()).toBe(words);
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(false);
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    expect(enable).not.toHaveBeenCalled();
  }, 15_000);

  it('keeps its words when a flow was started meanwhile, and names that flow', async () => {
    draw();
    const words = await draft(openers()[0]!);
    link(false, 1); draw(); link(true, 2); caps(CAPS); running('from-elsewhere', 8); draw();
    expect(text()).toBe(words);
    expect(q('[data-flow-setup]')!.textContent).toContain('from-elsewhere');
    expect(enable).not.toHaveBeenCalled();
  }, 15_000);

  it('with no draft open the page leaves with the machine, as before', () => {
    draw(); expect(q('[data-flow-page]')).not.toBeNull();
    link(false, 1); draw();
    expect(q('[data-flow-page]')).toBeNull();
    expect(q('[data-test-tabs]')!.textContent).not.toContain('flow');
  });

  it('closed while the machine is away, the draft keeps nothing open', async () => {
    draw(); await draft(openers()[0]!);
    link(false, 1); draw();
    act(() => root.render(<FlowContext.Provider value={undefined}><div /></FlowContext.Provider>));
    draw();
    expect(q('[data-flow-page]')).toBeNull();
  }, 15_000);
});

/** The flow in force ends by its own time, or others fill the last place, while the machine is away. */
it.each(['the other flow ended', 'the last place was filled', 'it takes one flow only'])('the draft of a flow beside others stays when the machine is back and %s', async (what) => {
  running('first', 7); draw();
  const words = await draft(openers().find((b) => b.textContent === t('flow-add-open'))!);
  link(false, 1); draw(); link(true, 2); caps(what === 'it takes one flow only' ? ['flow.v1', 'flow.give.v1'] : CAPS);
  if (what === 'the other flow ended') event({ body: 'flowChanged', producerId: N, flowChanged: { projectId: P, name: 'first', flowSha256: new Uint8Array(32).fill(7),
    state: agora.v1.FlowState.FLOW_STATE_EXPIRED, teamVersion: 3 } });
  if (what === 'the last place was filled') for (const sha of [8, 9, 10, 11, 12, 13, 14]) event({ body: 'flowChanged', producerId: N,
    flowChanged: { projectId: P, name: `more-${sha}`, flowSha256: new Uint8Array(32).fill(sha), state: agora.v1.FlowState.FLOW_STATE_ENABLED, teamVersion: sha } });
  draw();
  expect(text()).toBe(words);
  if (what === 'the last place was filled') expect(v.flows?.get(teamKey(P, N))?.beside).toHaveLength(7);
  // A board that takes one flow only: the statement would end the running one, and the draft says so.
  if (what === 'it takes one flow only') expect(q('[data-flow-replace]')!.textContent).toContain('first');
  expect(enable).not.toHaveBeenCalled();
}, 15_000);

it('the draft of a flow beside others keeps its words too', async () => {
  running('first', 7); draw();
  const add = openers().find((b) => b.textContent === t('flow-add-open'))!;
  const words = await draft(add);
  link(false, 1); draw();
  expect(text()).toBe(words);
  expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
  link(true, 2); draw(); caps(CAPS); draw();
  expect(text()).toBe(words);
  expect(enable).not.toHaveBeenCalled();
}, 15_000);
