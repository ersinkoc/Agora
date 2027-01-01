// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { TeamContext, type TeamSource } from '../components/teamSource';
import { setLanguage, t } from '../i18n';
import { teamKey, WIRE_ROLE } from '../net/team';
import { DEMO_TEAM, fixedFlowSource } from './flowDemo';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import { SetupFlowDialog } from './SetupFlow';
import { SpecialistNotice } from './SpecialistFlow';

const identity = { node: 'winpc', agent: 'agent-2', firstRun: '01'.repeat(16) };
const run = '02'.repeat(16);
const agent = { ...identity, name: 'Taylor', machine: 'Studio', running: true, run };
const pin = { slot: 'developer', id: '2', revision: '3', run };
const team = { ...DEMO_TEAM, version: '4', agents: [agent], roles: DEMO_TEAM.roles.map(r => ({ ...r, agent: { ...r.agent!, running: true } })) };
const role = { id: 2, revision: 3 };
const teams: TeamSource = {
  specialists: true, agents: [], online: new Set(['winpc']), speaks: () => true,
  teams: new Map([[teamKey('p', ''), { projectId: 'p', writer: '', version: '4', members: [{ identity, boundRun: run, role: 'developer' }] }]]),
  send: async () => ({ specialistCatalogue: { projectId: 'p', teamVersion: 4,
    definitions: [{ name: 'Design', icon: 'palette', instructions: 'Check spacing.', role, base: WIRE_ROLE.developer }],
    assignments: [{ agent: { nodeId: 'winpc', agentId: 'agent-2', firstRunId: new Uint8Array(16).fill(1) }, runId: new Uint8Array(16).fill(2), role }],
  } }),
};
const enable = vi.fn(async () => {});
const source = { ...fixedFlowSource('p', Date.now()), enable, specialistsOffered: () => true, team: () => team };
const current = { ...source.flow('p')!, bindings: [{ slot: 'developer', agent }, { slot: 'reviewer', role: 'reviewer' as const }],
  specialists: { text: new TextEncoder().encode(LEAD_DEV_REVIEW_TOML), pins: [pin] } };
let root: Root;
const button = (selector: string) => document.querySelector<HTMLButtonElement>(selector)!;
async function mount(el: React.ReactNode) {
  setLanguage('en');
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () => root.render(<TeamContext.Provider value={teams}>{el}</TeamContext.Provider>));
  await act(async () => { await vi.dynamicImportSettled(); });
}
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = '';
  enable.mockClear();
});

it('confirms the selected specialist and sends the exact assignment after review', async () => {
  await mount(<SetupFlowDialog source={source} flowKey="p" onClose={() => {}} />);
  act(() => button('[data-flow-part="developer"] [aria-pressed]').click());
  await act(async () => { button('[data-flow-start]').click(); await new Promise(r => setTimeout(r, 20)); });
  const part = button('[data-flow-sign-part="developer"]').textContent;
  expect(part).toContain('Taylor');
  expect(part).toContain('Check spacing.');
  await act(async () => button('[data-flow-sign-go]').click());
  expect(enable).toHaveBeenCalledWith('p', expect.objectContaining({ specialists: { teamVersion: '4', pins: [pin] } }));
});

it('a flow added beside the running one names it as soon as a specialist makes the statement replace it', async () => {
  const running = { ...source.flow('p')!, name: 'night-run' };
  await mount(<SetupFlowDialog source={{ ...source, manyOffered: () => true, flow: () => running, flows: () => [running] }} flowKey="p" onClose={() => {}} />);
  expect(document.querySelector('[data-flow-replace]')).toBeNull();
  act(() => button('[data-flow-part="developer"] [aria-pressed]').click());
  expect(button('[data-flow-replace]').textContent).toContain('night-run');
  await act(async () => { button('[data-flow-start]').click(); await new Promise(r => setTimeout(r, 20)); });
  expect(button('[data-flow-sign-confirm]').textContent).toContain('night-run');
});

it('refuses the signature when another flow came into force than the one the box names', async () => {
  const flows = (name: string, sha: string) => { const f = { ...source.flow('p')!, name, sha }; return { ...source, manyOffered: () => true, flow: () => f, flows: () => [f] }; };
  const draw = (now: typeof source) => <SetupFlowDialog source={now} flowKey="p" onClose={() => {}} />;
  const before = flows('night-run', 'aa'.repeat(32));
  await mount(draw(before));
  act(() => button('[data-flow-part="developer"] [aria-pressed]').click());
  await act(async () => { button('[data-flow-start]').click(); await new Promise(r => setTimeout(r, 20)); });
  expect(button('[data-flow-sign-go]').disabled).toBe(false);
  await act(async () => root.render(<TeamContext.Provider value={teams}>{draw(flows('from-elsewhere', 'bb'.repeat(32)))}</TeamContext.Provider>));
  expect(button('[data-flow-sign-held]').textContent).toBe(t('flow-machine-changed'));
  expect(button('[data-flow-sign-go]').disabled).toBe(true);
  await act(async () => button('[data-flow-sign-go]').click());
  expect(enable).not.toHaveBeenCalled();
});

it('blocks a stale revision until selected again, including after reopening the board', async () => {
  const stale = { ...current, specialists: { ...current.specialists, pins: [{ ...pin, revision: '2' }] } };
  await mount(<><SpecialistNotice source={source} flow={stale} />
    <SetupFlowDialog source={source} flowKey="p" current={stale} onClose={() => {}} /></>);
  expect(button('[role=status]').textContent).toContain('Choose again');
  expect(button('[role=status]').textContent).toContain('Design');
  expect(button('[role=status]').textContent).toContain('Taylor');
  expect(button('[data-flow-start]').disabled).toBe(true);
  act(() => button('[data-flow-part="developer"] [aria-pressed]').click());
  expect(button('[data-flow-start]').disabled).toBe(false);
  expect(enable).not.toHaveBeenCalled();
});

it('does not silently replace a specialist enable with a named agent if the writer drops support', async () => {
  await mount(<SetupFlowDialog source={{ ...source, specialistsOffered: () => false }} flowKey="p" current={current} onClose={() => {}} />);
  expect(button('[data-flow-start]').disabled).toBe(true);
  const badge = button('[data-flow-part="developer"] [aria-pressed]');
  act(() => badge.click());
  expect(button('[data-flow-start]').disabled).toBe(true);
  expect(badge.disabled).toBe(true);
  act(() => button('[data-flow-specialist-clear]').click());
  expect(button('[data-flow-start]').disabled).toBe(false);
  expect(enable).not.toHaveBeenCalled();
});

it('rejects a changed run between review and confirmation', async () => {
  const local = { ...team, agents: [{ ...agent }] };
  await mount(<SetupFlowDialog source={{ ...source, team: () => local }} flowKey="p" current={current} onClose={() => {}} />);
  await act(async () => { button('[data-flow-start]').click(); await new Promise(r => setTimeout(r, 20)); });
  expect(button('[data-flow-sign-go]').disabled).toBe(false);
  local.agents[0]!.run = '07'.repeat(16);
  await act(async () => button('[data-flow-sign-go]').click());
  expect(enable).not.toHaveBeenCalled();
  expect(button('[data-flow-sign-go]')).toBeNull();
});

it.each([
  [{ ...agent, run: '07'.repeat(16) }, 'different session'],
  [{ ...agent, running: false }, 'unavailable'],
  [{ ...agent, firstRun: '08'.repeat(16) }, 'assignment is unavailable'],
] as const)('explains the affected part without borrowing a replacement’s name (%s)', async (member, reason) => {
  const local = { ...team, agents: [{ ...member, name: 'Sam' }] };
  await mount(<SpecialistNotice source={{ ...source, team: () => local }} flow={current} />);
  const notice = button('[role=status]').textContent!;
  expect(notice).toContain('Developer');
  expect(notice).toContain(reason);
  expect(notice.includes('Sam')).toBe(member.firstRun === agent.firstRun);
  expect(notice).not.toContain('Check spacing.');
});

it('does not warn about a matching specialist', async () => {
  await mount(<SpecialistNotice source={source} flow={current} />);
  expect(button('[role=status]')).toBeNull();
});

it('does not present a different specialty as a revision of the one the owner chose', async () => {
  const other = { ...current, specialists: { ...current.specialists, pins: [{ ...pin, id: '1' }] } };
  await mount(<SpecialistNotice source={source} flow={other} />);
  const notice = button('[role=status]').textContent!;
  expect(notice).toContain('Taylor');
  expect(notice).toContain('confirmed assignment');
  expect(notice).not.toContain('Design');
});

it('keeps internal identifiers out of the notice when the agent tile is missing', async () => {
  const local = { ...team, agents: [{ ...agent, running: false, name: agent.agent, machine: agent.node }] };
  await mount(<SpecialistNotice source={{ ...source, team: () => local }} flow={current} />);
  const notice = button('[role=status]').textContent!;
  expect(notice).toContain('Developer');
  expect(notice).not.toContain(agent.agent);
  expect(notice).not.toContain(agent.node);
});
