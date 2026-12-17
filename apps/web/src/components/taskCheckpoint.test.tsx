// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { boardEditApi, type BoardEditApi } from '../net/boardEdit';
import { handOnsNow, resetHandOns } from '../net/handingOn';
import { TASK_TRANSFER_CAPABILITY, TASK_TRANSFER_SHARED_CAPABILITY, type TransferRequest } from '../net/taskTransfer';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { teamKey, type TeamV } from '../net/team';
import { GiveContext, type GiveApi } from './GiveTask';
import { TeamContext } from './ProjectTeam';
import { CheckpointSection } from './TaskCheckpoint';

const agent = (id: string, name: string, machineId = 'lap'): AgentTileModel => ({
  id, name, machineId, machine: machineId, projectId: 'p', state: 'working', accent: '', preview: '', workspace: '',
  runId: new Uint8Array(16).fill(2), firstRunId: '01'.repeat(16),
});
const give: GiveApi = { agents: [agent('lap/a', 'amber'), agent('lap/b', 'birch')], machines: [], send: async () => ({ ok: true, queued: false }) };
const checkpoint = {
  summary: 'Parser done <b>bold</b>\nnext: the lexer', commits: ['ab'.repeat(20)], branch: 'work/parser', paths: ['src/parse.rs'],
  claimRevision: 4, holderAgentId: 'a', writtenAtMs: 1,
};
const card = (extra: Partial<BoardTaskModel> = {}): BoardTaskModel & { taskId: string } =>
  ({ id: 'p/t-1', taskId: 't-1', title: 'Parser', status: 'claimed', owner: 'amber', ownerId: 'lap/a', checkpoint, ...extra });
const nodeBoard: BoardModel = { projectId: 'p', project: 'P', writer: { id: 'lap', name: 'lap' }, folders: [], leases: [], tasks: [] };
const sharedBoard: BoardModel = { projectId: 'p', project: 'P', shared: true, folders: [], leases: [], tasks: [] };

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

function render(board: BoardModel, task: BoardTaskModel & { taskId: string }, transfer?: BoardEditApi['transfer'], onMoved = () => {},
  options: { shared?: boolean; give?: GiveApi } = {}) {
  act(() => root.render(<GiveContext.Provider value={options.give ?? give}><CheckpointSection board={board} task={task} transfer={transfer}
    transferShared={options.shared} onMoved={onMoved} /></GiveContext.Provider>));
}
const button = (name: string) => [...host.querySelectorAll('button')].find(b => b.textContent?.trim() === name);
async function click(name: string) {
  const target = button(name);
  if (!target) throw new Error(`No button named ${name}`);
  await act(async () => target.click());
}

it('offers the hand-on to the owner of the whole hub only', () => {
  const command = vi.fn(async () => ({ taskTransfer: { claimRevision: 5 } }));
  expect(boardEditApi(command, [TASK_TRANSFER_CAPABILITY], 'member').transfer).toBeUndefined();
  expect(boardEditApi(command, [], 'owner').transfer).toBeUndefined();
  expect(boardEditApi(command, [TASK_TRANSFER_CAPABILITY], 'owner').transfer).toBeDefined();
  // S8b: the shared board's hand-on by the hub's own word beside the transfer, still the owner's only.
  expect(boardEditApi(command, [TASK_TRANSFER_CAPABILITY], 'owner').transferShared).toBeUndefined();
  expect(boardEditApi(command, [TASK_TRANSFER_CAPABILITY, TASK_TRANSFER_SHARED_CAPABILITY], 'owner').transferShared).toBe(true);
  expect(boardEditApi(command, [TASK_TRANSFER_SHARED_CAPABILITY], 'owner').transferShared).toBeUndefined();
  expect(boardEditApi(command, [TASK_TRANSFER_CAPABILITY, TASK_TRANSFER_SHARED_CAPABILITY], 'member').transferShared).toBeUndefined();
});

it('shows the holder\'s words as plain text with the refs and the check', () => {
  render(nodeBoard, card({
    checkpoint: { ...checkpoint, check: { nodeId: 'lap', reach: 2, missing: 'work/parser', checkedAtMs: 2 } },
    lastTransfer: { by: 'leader:lap/b', fromAgentId: 'lap/b', toAgentId: 'lap/a', atMs: 1 },
  }));
  const quote = host.querySelector('blockquote');
  expect(quote?.textContent).toContain('Parser done <b>bold</b>');
  expect(quote?.querySelector('b')).toBeNull();
  expect(host.textContent).toContain('abababababab');
  expect(host.textContent).not.toContain('ab'.repeat(20));
  expect(host.textContent).toContain('src/parse.rs');
  expect(host.textContent).toContain('does not have work/parser yet');
  expect(host.textContent).toContain('birch handed it on for you from birch to amber');
  expect(host.textContent).toContain('Written by amber');
});

// t-6710: the card's "handed it on for you" line says "(former leader)" by the same comparison as its history.
it('says the leader who handed a card on is a former leader when the held team has another', () => {
  const leader = (agent: string): TeamV => ({ projectId: 'p', writer: 'lap', version: '1', members: [{ identity: { node: 'lap', agent, firstRun: '01'.repeat(16) }, role: 'leader' }] });
  const task = card({ lastTransfer: { by: 'leader:lap/b', fromAgentId: 'lap/b', toAgentId: 'lap/a', atMs: 1 } });
  const shown = (team: TeamV | undefined) => {
    const source = { teams: team ? new Map([[teamKey('p', 'lap'), team]]) : new Map<string, TeamV>(), agents: [], online: new Set<string>(), speaks: () => true };
    act(() => root.render(<TeamContext.Provider value={source}><GiveContext.Provider value={give}><CheckpointSection board={nodeBoard} task={task} onMoved={() => {}} /></GiveContext.Provider></TeamContext.Provider>));
    return host.textContent ?? '';
  };
  expect(shown(leader('x'))).toContain('birch (former leader) handed it on for you from birch to amber');
  expect(shown(leader('b'))).toContain('birch handed it on for you from birch to amber');
  expect(shown(leader('b'))).not.toContain('former');
  expect(shown(undefined)).not.toContain('former');
});

it('shows the shared board\'s hand-on as not available yet on a hub that does not take it', () => {
  render(sharedBoard, card(), vi.fn());
  expect(button(t('handon-open'))?.disabled).toBe(true);
  expect(host.textContent).toContain(t('handon-shared-not-yet'));
});

it('is not offered without a checkpoint', () => {
  render(nodeBoard, card({ checkpoint: undefined }), vi.fn());
  expect(button(t('handon-open'))).toBeUndefined();
  expect(host.textContent).toContain(t('board-checkpoint-none'));
});

it('hands the task on to an agent of that machine, and a retry repeats the same request', async () => {
  const sent: TransferRequest[] = [];
  const transfer = vi.fn(async (request: TransferRequest) => {
    sent.push(request);
    if (sent.length === 1) throw Object.assign(new Error(), { code: 'task.leases_held', params: { paths: 'src/parse.rs' } });
    return { claimRevision: 5, replayed: false };
  });
  const moved = vi.fn();
  render(nodeBoard, card(), transfer, moved);
  await click(t('handon-open'));
  expect([...host.querySelectorAll('option')].map(o => o.textContent)).toEqual(['birch']);
  expect(host.textContent).toContain(t('handon-stays'));
  await click(t('handon-confirm-button'));
  expect(host.querySelector('[role="alert"]')?.textContent).toContain('still holds files (src/parse.rs)');
  await click(t('handon-confirm-button'));
  expect(sent).toHaveLength(2);
  expect(sent[0]).toMatchObject({ projectId: 'p', taskId: 't-1', claimRevision: 4, localBoardNodeId: 'lap', target: { nodeId: 'lap', agentId: 'b' } });
  expect([...sent[1]!.transferId as Uint8Array]).toEqual([...sent[0]!.transferId as Uint8Array]);
  expect(host.querySelector('[role="status"]')?.textContent).toBe('Handed on to birch.');
  expect(moved).toHaveBeenCalledOnce();
});

it('does not hand on from a claim that moved on while the confirmation was open', async () => {
  const transfer = vi.fn();
  render(nodeBoard, card(), transfer);
  await click(t('handon-open'));
  render(nodeBoard, card({ checkpoint: { ...checkpoint, claimRevision: 6 } }), transfer);
  expect(button(t('handon-confirm-button'))).toBeUndefined();
  expect(host.textContent).toContain(t('board-task-claim-changed'));
  expect(transfer).not.toHaveBeenCalled();
});

/** S8b: agents of the project on two machines that take a shared hand-on, and one on a machine that does not. */
const sharedGive: GiveApi = {
  agents: [agent('lap/a', 'amber'), agent('desk/b', 'birch', 'desk'), agent('old/c', 'cedar', 'old')],
  machines: [{ id: 'lap', name: 'Laptop' }, { id: 'desk', name: 'Desk' }, { id: 'old', name: 'Old box' }],
  transferNodes: new Set(['lap', 'desk']),
  send: async () => ({ ok: true, queued: false }),
};

it('tells two machines of one name apart in the hand-on list (the id follows the name only then)', async () => {
  const twins: GiveApi = {
    agents: [agent('lap/a', 'amber'), agent('desk/b', 'birch', 'desk'), agent('old/c', 'cedar', 'old')],
    machines: [{ id: 'lap', name: 'Box' }, { id: 'desk', name: 'Box' }, { id: 'old', name: 'Solo' }],
    transferNodes: new Set(['lap', 'desk', 'old']),
    send: async () => ({ ok: true, queued: false }),
  };
  render(sharedBoard, card(), vi.fn(), () => {}, { shared: true, give: twins });
  await click(t('handon-open'));
  expect([...host.querySelectorAll('option')].map(o => o.textContent)).toEqual([
    `birch on ${t('machine-name-id', { name: 'Box', id: 'desk' })}`, 'cedar on Solo']);
});

it('hands a shared task on to an agent on another machine that takes it, and says so while the hub works', async () => {
  const sent: TransferRequest[] = [];
  let answer: (value: { claimRevision: number; replayed: boolean }) => void = () => {};
  const transfer = vi.fn((request: TransferRequest) => {
    sent.push(request);
    if (sent.length === 1) return Promise.reject(Object.assign(new Error(), { code: 'node.timeout', params: { node_id: 'desk' } }));
    return new Promise<{ claimRevision: number; replayed: boolean }>((resolve) => { answer = resolve; });
  });
  const moved = vi.fn();
  resetHandOns();
  render(sharedBoard, card(), transfer, moved, { shared: true, give: sharedGive });
  expect(host.textContent).not.toContain(t('handon-shared-not-yet'));
  await click(t('handon-open'));
  expect([...host.querySelectorAll('option')].map(o => o.textContent)).toEqual(['birch on Desk']);
  await click(t('handon-confirm-button'));
  expect(host.querySelector('[role="alert"]')?.textContent).toBe(t('handon-machine-silent', { machine: 'Desk' }));
  await click(t('handon-confirm-button'));
  expect(host.textContent).toContain(t('handon-pending'));
  expect(button(t('handon-confirm-button'))?.disabled).toBe(true);
  // The status bar's work in progress (t-4140): the hand-on while the hub and the other machine work, gone once it is answered.
  expect(handOnsNow()).toMatchObject([{ task: 'Parser', machine: 'Desk', projectId: 'p' }]);
  await act(async () => answer({ claimRevision: 5, replayed: false }));
  expect(handOnsNow()).toEqual([]);
  expect(sent).toHaveLength(2);
  expect(sent[0]).toMatchObject({ projectId: 'p', taskId: 't-1', claimRevision: 4, localBoardNodeId: '', target: { nodeId: 'desk', agentId: 'b' } });
  expect([...sent[1]!.transferId as Uint8Array]).toEqual([...sent[0]!.transferId as Uint8Array]);
  expect(host.querySelector('[role="status"]')?.textContent).toBe('Handed on to birch.');
  expect(host.textContent).not.toContain(t('handon-pending'));
  expect(moved).toHaveBeenCalledOnce();
});

it('says when no machine of the project can take a shared task now', async () => {
  render(sharedBoard, card(), vi.fn(), () => {}, { shared: true, give: { ...sharedGive, transferNodes: new Set(['lap']) } });
  await click(t('handon-open'));
  expect(host.textContent).toContain(t('handon-no-targets-shared'));
  expect(button(t('handon-confirm-button'))).toBeUndefined();
});

it('drops in-flight hand-on state when the task changes', async () => {
  resetHandOns();
  let resolveTransfer!: (v: { claimRevision: number; replayed: boolean }) => void;
  const slowTransfer = () => new Promise<{ claimRevision: number; replayed: boolean }>(r => { resolveTransfer = r; });
  const moved = vi.fn();
  render(nodeBoard, card({ taskId: 't-1' }), slowTransfer, moved);
  await click(t('handon-open'));
  await click(t('handon-confirm-button'));
  expect(handOnsNow()).toHaveLength(1);

  render(nodeBoard, card({ id: 'p/t-2', taskId: 't-2', title: 'Other' }), slowTransfer, moved);
  await act(async () => resolveTransfer({ claimRevision: 5, replayed: false }));

  expect(moved).not.toHaveBeenCalled();
  expect(host.querySelector('[role="status"]')).toBeNull();
  expect(handOnsNow()).toEqual([]);
});

it('clears pending and ignores stale resolution when transfer drops and recovers (F517004)', async () => {
  resetHandOns();
  let resolveStale!: (v: { claimRevision: number; replayed: boolean }) => void;
  const staleTransfer = vi.fn(() => new Promise<{ claimRevision: number; replayed: boolean }>(r => { resolveStale = r; }));
  const freshTransfer = vi.fn(async () => ({ claimRevision: 5, replayed: false }));
  const moved = vi.fn();
  render(nodeBoard, card(), staleTransfer, moved);
  await click(t('handon-open'));
  await click(t('handon-confirm-button'));
  expect(button(t('handon-confirm-button'))?.disabled).toBe(true);

  render(nodeBoard, card(), undefined, moved);
  render(nodeBoard, card(), freshTransfer, moved);
  expect(button(t('handon-open'))?.disabled).toBe(false);

  await act(async () => resolveStale({ claimRevision: 5, replayed: false }));
  expect(moved).not.toHaveBeenCalled();
});
