// @vitest-environment jsdom
// t-11993 (after t-11979): a team change, a start permission and a flow stop refused by a machine that cannot read one of its trust files
// whole (`device.trust_file_unreadable` {node_id, file}) said only their general failure ("Try again"). Now the shared error words say
// it, naming the machine and the file; the refusals they have words of their own for keep them.
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { CommandError } from '../net/live';
import { setStartGrantAccess, startGrantAccess, START_GRANT_CAPABILITY } from '../net/startGrant';
import { runHex, teamKey, type TeamV } from '../net/team';
import type { BoardModel, MachineModel } from '../net/view';
import { StopFlowButton } from '../flows/FlowBoard';
import type { FlowSource, ProjectFlow } from '../flows/flowSource';
import { ProjectTeam } from './ProjectTeam';
import { StartGrantConfirm } from './StartGrants';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setStartGrantAccess(undefined); setLanguage('en'); document.body.replaceChildren(); });

const unreadable = () => new CommandError('device.trust_file_unreadable', { node_id: 'laptop', file: 'device-revocations' });
const alertText = () => [...document.querySelectorAll('[role="alert"]')].map((a) => a.textContent ?? '').join(' | ');
const namesTheFile = (text: string) => {
  expect(text).toContain('laptop');
  expect(text).toContain('device-revocations');
  expect(text).not.toContain('Try again');
};
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };
const flush = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });

// The team: as projectTeamActions.test.tsx.
const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
const agent = (id: string, first: number, live: number): AgentTileModel => ({ id: `m1/${id}`, name: `${id} name`, accent: '#888', kind: 'claude', machine: 'm1', machineId: 'm1',
  workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: hex(first), runId: run(live) });
const team: TeamV = { projectId: 'p', writer: '', version: '7', members: [
  { identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
] };
const showTeam = (send: TeamSource['send']) => {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: [agent('agent-1', 1, 11), agent('agent-5', 5, 15)],
    online: new Set(['m1']), speaks: () => true, send };
  act(() => root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>));
};

const machine: MachineModel = { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: [START_GRANT_CAPABILITY] };
const flow: ProjectFlow = { key: 'p1', projectId: 'p1', name: 'nightly', sha: 'a'.repeat(64), state: 'enabled', bindings: [],
  limits: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 }, issuedAtMs: 1000, expiresAtMs: 5000, changedAtMs: 1000, includeSkipPermissions: false };
const stopFlow = async (refusal: unknown) => {
  const source: FlowSource = { owner: () => true, machines: () => [], stop: vi.fn(async () => { throw refusal; }), offered: () => true, version: 1, flow: () => undefined };
  await act(async () => { root.render(<section tabIndex={-1}><StopFlowButton source={source} flow={flow} fallbackFocus={() => host.querySelector('section')} /></section>); });
  await click(host.querySelector('[data-flow-stop="flow"]'));
  await click(document.body.querySelector('[data-danger] button.kit-btn--danger'));
  await flush();
};

describe('a refusal for a trust file the machine cannot read (t-11993)', () => {
  it('a team change says it in its dialog, under "The team was not changed"', async () => {
    showTeam(async () => { throw unreadable(); });
    await click(button('Change leader'));
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    await click(button('Make leader'));
    namesTheFile(document.querySelector('[data-team-dialog] [role=alert]')?.textContent ?? '');
    expect(document.querySelector('[data-team-dialog] .kit-callout__title')?.textContent).toBe(t('team-refused-title'));
  });

  it('allowing the leader (an owner-signed team permission the machine checks) says it in the permission dialog', async () => {
    const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: [agent('agent-1', 1, 11)], online: new Set(['m1']),
      speaks: () => true, send: async () => { throw unreadable(); },
      grants: { offered: (b) => !b.writer, sign: async () => ({ projectId: 'p', end: false }) } };
    act(() => root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>));
    await click(document.querySelector('[data-team-permission-open]'));
    await click(document.querySelector('[data-team-permission-confirm]'));
    await flush();
    const box = [...document.querySelectorAll('[role=dialog] .kit-callout[role=alert]')];
    expect(box).toHaveLength(1);
    expect(box[0]?.querySelector('.kit-callout__title')?.textContent).toBe(t('team-refused-title'));
    namesTheFile(box[0]?.textContent ?? '');
  });

  it('ending a start permission says it', async () => {
    const command = vi.fn(async () => { throw unreadable(); });
    setStartGrantAccess(startGrantAccess(command, {} as never, () => []));
    act(() => root.render(<StartGrantConfirm ask={{ what: 'end', machine, projectId: 'github.com/acme/shop', running: 0 }} onClose={() => {}} onDone={() => {}} />));
    await click(button(t('start-grant-end-confirm')));
    await flush();
    expect(command).toHaveBeenCalledTimes(1);
    namesTheFile(alertText());
  });

  it('stopping a flow says it, and an unknown failure keeps "The flow was not stopped"', async () => {
    // FlowStop rejects with the refusal itself for a code the window has no words of its own for (flowRefused, t-11979).
    await stopFlow({ code: 'device.trust_file_unreadable', params: { node_id: 'laptop', file: 'device-revocations' } });
    namesTheFile(alertText());
    act(() => root.unmount());
    root = createRoot(host);
    document.body.replaceChildren(host);
    await stopFlow('flow-setup-failed');
    expect(alertText()).toBe(t('flow-stop-failed'));
  });
});
