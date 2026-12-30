// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { BOARD_EDIT_CAPABILITY, BOARD_FINISH_CAPABILITY, BOARD_HISTORY_CAPABILITY, boardEditApi, boardEditError, machineBoardEditApi, waitsForReview, type BoardEditApi } from '../net/boardEdit';
import { boardFinishMessage } from '../net/boardFinish';
import { clearReloadDrafts } from '../net/reloadDrafts';
import { giveAsk, giveRequest } from '../net/give';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardTaskDialog, taskIsStale } from './BoardTaskDetails';
import { FlowContext } from '../flows/flowSource';
import { fixedFlowSource, LEAD_DEV_REVIEW } from '../flows/flowDemo';
import { BoardColumns } from './BoardBody';
import { saveLanePrefs } from './boardColumnPrefs';
import { ALL_TASKS, choreTasks } from './boardChores';
import { GiveContext, type GiveApi } from './GiveTask';
import { ContextMenuHost, closeContextMenu } from '../layout/ContextMenu';
import { BoardEditContext } from './boardContexts';
import { TeamContext } from './teamSource';
import { teamKey, type TeamV } from '../net/team';

const task = (id: string, extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({
  id: `p/${id}`, taskId: id, title: `Task ${id}`, status: 'open', owner: '', ...extra,
});
const board = (tasks: BoardTaskModel[], extra: Partial<BoardModel> = {}): BoardModel =>
  ({ projectId: 'p', project: 'Release', shared: true, folders: [], leases: [], tasks, ...extra });
const candidate = (id: string, machineId: string): AgentTileModel =>
  ({ id, machineId, machine: machineId, name: id, projectId: 'p', state: 'idle', accent: '', preview: '', workspace: '' });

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
  giveAsk.cancel();
  vi.unstubAllGlobals();
});

function render(model: BoardModel, api?: BoardEditApi, give?: GiveApi) {
  act(() => root.render(<GiveContext.Provider value={give}><BoardEditContext.Provider value={api}><BoardColumns board={model} /></BoardEditContext.Provider></GiveContext.Provider>));
}
function button(name: string) {
  return [...document.querySelectorAll('button')].find(item => (item.getAttribute('aria-label') ?? item.textContent?.trim()) === name);
}
async function click(name: string) {
  const target = button(name);
  if (!target) throw new Error(`No button named ${name}`);
  await act(async () => target.click());
}
function inputValue(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  const type = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
  Object.getOwnPropertyDescriptor(type.prototype, 'value')?.set?.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
}

it('routes board reads and edits to the hub and exposes writes only to the owner', async () => {
  const command = vi.fn(async () => ({ taskRead: { detail: 'The test passes' } }));
  const caps = [BOARD_EDIT_CAPABILITY, BOARD_HISTORY_CAPABILITY];
  const member = boardEditApi(command, caps, 'member');
  expect(member.edit).toBeUndefined();
  expect(member.takeBack).toBeUndefined();
  expect(await member.read?.('p', 't-3')).toEqual({ detail: 'The test passes' });
  expect(command).toHaveBeenLastCalledWith('', { taskRead: { projectId: 'p', taskId: 't-3' } });
  const owner = boardEditApi(command, caps, 'owner');
  await owner.edit?.('p', { place: { taskId: 't-3', beforeTaskId: 't-4' } });
  expect(command).toHaveBeenLastCalledWith('', { boardEdit: { projectId: 'p', place: { taskId: 't-3', beforeTaskId: 't-4' } } });
  expect(boardEditApi(command, [], 'owner')).toEqual({});
});

it('says on the card when a person, not an agent, marked a task done or sent it to review (ADR-0163 Amendment A)', () => {
  saveLanePrefs('hub:p', { 'col:done': { fold: false } });
  render(board([
    task('t-1', { status: 'done' }),
    task('t-2', { status: 'done', owner: 'claude · violet', ownerId: 'n/a' }),
    task('t-3', { status: 'review', review: { revision: 1, state: 'pending', byPerson: true } }),
    task('t-4', { status: 'review', owner: 'claude · violet', ownerId: 'n/a', review: { revision: 1, state: 'pending' } }),
  ], { reviewEnabled: true }));
  const text = (id: string) => document.querySelector(`[data-task-id="p/${id}"]`)?.textContent ?? '';
  expect(text('t-1')).toContain(t('board-card-marked-done-by-person'));
  expect(text('t-2')).not.toContain(t('board-card-marked-done-by-person'));
  expect(text('t-3')).toContain(t('board-card-sent-to-review-by-person'));
  expect(text('t-4')).not.toContain(t('board-card-sent-to-review-by-person'));
});

it('offers Mark done and Send to review only to the owner on a hub that takes them (ADR-0163 Amendment A)', async () => {
  const command = vi.fn(async () => ({}));
  const caps = [BOARD_EDIT_CAPABILITY, BOARD_HISTORY_CAPABILITY];
  expect(boardEditApi(command, caps, 'owner').finish).toBeUndefined();
  expect(boardEditApi(command, [...caps, BOARD_FINISH_CAPABILITY], 'member').finish).toBeUndefined();
  const owner = boardEditApi(command, [...caps, BOARD_FINISH_CAPABILITY], 'owner');
  await owner.finish?.('p', 't-3', 'review', 0, 'check the copy');
  expect(command).toHaveBeenLastCalledWith('', { boardEdit: { projectId: 'p', finish: {
    taskId: 't-3', target: agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_REVIEW, claimRevision: 0, reason: 'check the copy',
  } } });
  await owner.finish?.('p', 't-4', 'done', 9, '');
  expect(command).toHaveBeenLastCalledWith('', { boardEdit: { projectId: 'p', finish: {
    taskId: 't-4', target: agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_DONE, claimRevision: 9, reason: '',
  } } });
});

it.each(['en', 'tr'])('distinguishes two checks by their saved step names in %s', async (lang) => {
  setLanguage(lang);
  const read = async () => ({ detail: '', history: ['tests · failed', 'lint · passed'].map(line => ({
    kind: agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_FLOW_STEP, actorAgentId: 'flow:release', text: line + ' · went back 0',
  })) });
  render(board([task('flow')]), { read });
  await click(t('board-task-details-for', { title: 'Task flow' }));
  const rows = document.querySelectorAll('[data-board-task-dialog] [data-flow-history-step]');
  expect(rows[0]?.textContent).toBe(lang === 'tr' ? 'Denetim başarısız: tests' : 'Check failed: tests');
  expect(rows[1]?.textContent).toBe(lang === 'tr' ? 'Denetim başarılı: lint' : 'Check passed: lint');
});

it('names the current column after a release without turning a raw step into a description', async () => {
  const K = agora.v1.TaskHistoryKind;
  const read = async () => ({ detail: '', history: [
    { kind: K.TASK_HISTORY_KIND_RELEASED, actorAgentId: 'n/a' },
    { kind: K.TASK_HISTORY_KIND_FLOW_STEP, actorAgentId: 'flow:release', text: 'wait-developer · blocked · went back 0' },
  ] });
  render(board([task('t-1', { fields: { stage: 1, releasedBy: 'flow', releaseReason: 'blocked' } })]), { read, stage: true });
  await click('Details for Task t-1');
  const dialog = document.querySelector('[data-board-task-dialog]')!;
  expect(dialog.textContent).not.toMatch(/Returned to Backlog|wait-developer|does not know at which step/);
  expect(dialog.querySelector('[data-flow-blocked]')?.textContent).toContain('To do');
  expect(dialog.textContent).toContain(t('flow-word-blocked'));
});

it('shows plain-text detail and history to a member, with no writes or local board reads', async () => {
  const read = vi.fn(async () => ({
    detail: '<b>literal</b>\nCheck\u202e', dependsOn: ['t-2'],
    history: [{ kind: agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_RELEASED, actorAgentId: 'n/a', text: '<img>' }],
  }));
  const tasks = [task('t-1'), task('t-2')];
  render(board(tasks, { writer: { id: 'n', name: 'Local' } }), { read });
  expect(button('Details for Task t-1')).toBeUndefined();
  // A scoped member may only see one of the shared board’s machines.
  render(board(tasks, { shared: undefined }), { read });
  await click('Details for Task t-1');
  expect(read).toHaveBeenCalledWith('p', 't-1');
  const dialog = document.querySelector('[data-board-task-dialog]');
  expect(dialog?.textContent).toContain('<b>literal</b>\nCheck\\u{202e}');
  expect(dialog?.textContent).toContain('Task given back');
  expect(dialog?.textContent).toContain('<img>');
  expect(dialog?.querySelector('b, img')).toBeNull();
  expect(button('Edit task')).toBeUndefined();
  expect(button('Take back')).toBeUndefined();
});

// t-3205 S11b: a leader's hand-on line names the leader by name, never as the raw `leader:` word; any other text stays as it was.
it('names the leader of a hand-on in the history, by name', async () => {
  const TRANSFERRED = agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_TRANSFERRED;
  const read = vi.fn(async () => ({
    detail: '',
    history: [
      { kind: TRANSFERRED, actorUserId: 'owner', actorAgentId: 'n/a', assigneeAgentId: 'm/b', text: 'leader:g/lead' },
      { kind: TRANSFERRED, actorUserId: 'owner', actorAgentId: 'm/b', assigneeAgentId: 'n/a', text: '' },
    ],
  }));
  render(board([task('t-1')], { shared: undefined }), { read });
  await click('Details for Task t-1');
  const dialog = document.querySelector('[data-board-task-dialog]');
  expect(dialog?.textContent).toContain(t('board-task-history-by-leader', { leader: 'g/lead', former: 'no' }));
  expect(dialog?.textContent).not.toContain('leader:g/lead');
});

// t-6239: a leader's give is a Dispatched line naming the leader the same way; a line of another kind keeps its text as it was.
it('names the leader of a give in the history, by name', async () => {
  const DISPATCHED = agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_DISPATCHED;
  const read = vi.fn(async () => ({
    detail: '',
    history: [
      { kind: DISPATCHED, actorUserId: 'owner', assigneeAgentId: 'm/b', text: 'leader:g/lead' },
      { kind: agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_RELEASED, actorAgentId: 'm/b', text: 'leader:x/y' },
    ],
  }));
  render(board([task('t-1')], { shared: undefined }), { read });
  await click('Details for Task t-1');
  const dialog = document.querySelector('[data-board-task-dialog]');
  expect(dialog?.textContent).toContain(t('board-task-history-by-leader', { leader: 'g/lead', former: 'no' }));
  expect(dialog?.textContent).not.toContain('leader:g/lead');
  expect(dialog?.textContent).toContain('leader:x/y');
});

// t-6710 (ADR-0155, M8.10): "(former leader)" when the leader the line names is not the held team's leader now; plain when it is, and
// when the window holds no team for the board.
function renderWithTeam(model: BoardModel, team: TeamV | undefined, api: BoardEditApi) {
  const source = { teams: team ? new Map([[teamKey(model.projectId, undefined), team]]) : new Map<string, TeamV>(), agents: [], online: new Set<string>(), speaks: () => true };
  act(() => root.render(<TeamContext.Provider value={source}><BoardEditContext.Provider value={api}><BoardColumns board={model} /></BoardEditContext.Provider></TeamContext.Provider>));
}
const teamOf = (...members: [string, string, 'leader' | 'developer'][]): TeamV => ({
  projectId: 'p', writer: '', version: '2', members: members.map(([node, agent, role]) => ({ identity: { node, agent, firstRun: '01'.repeat(16) }, role })),
});
const formerLeaderRead = vi.fn(async () => ({
  detail: '',
  history: [{ kind: agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_DISPATCHED, actorUserId: 'owner', assigneeAgentId: 'm/b', text: 'leader:g/lead' }],
}));
async function historyLine(team: TeamV | undefined): Promise<string> {
  renderWithTeam(board([task('t-1')], { shared: undefined }), team, { read: formerLeaderRead } as unknown as BoardEditApi);
  await click('Details for Task t-1');
  return document.querySelector('[data-board-task-dialog]')?.textContent ?? '';
}
it('says "former leader" on a give by a leader the team no longer has', async () => {
  expect(await historyLine(teamOf(['g', 'new', 'leader']))).toContain(t('board-task-history-by-leader', { leader: 'g/lead', former: 'yes' }));
});
it('says "former leader" when the team has no leader at all now', async () => {
  const said = await historyLine(teamOf(['m', 'b', 'developer']));
  expect(said).toContain(t('board-task-history-by-leader', { leader: 'g/lead', former: 'yes' }));
  expect(said).toContain('(former leader)');
});
it('does not say it for the leader in force, or without a team to compare with', async () => {
  const current = await historyLine(teamOf(['g', 'lead', 'leader']));
  expect(current).toContain(t('board-task-history-by-leader', { leader: 'g/lead', former: 'no' }));
  expect(current).not.toContain('former');
  expect(await historyLine(undefined)).not.toContain('former');
});

it('never says a read of a card may have changed the board, nor that nothing on it was changed (t-13602)', async () => {
  const read = vi.fn(async () => { throw { code: 'node.timeout', params: { node_id: 'm' } }; });
  renderWithTeam(board([task('t-1')], { shared: undefined }), undefined, { read } as unknown as BoardEditApi);
  await click('Details for Task t-1');
  const said = document.querySelector('[data-board-task-dialog]')?.textContent ?? '';
  expect(read).toHaveBeenCalled();
  expect(said).not.toContain(t('board-task-uncertain'));
  expect(said).not.toContain(t('board-task-not-done'));
});

it('lets a scoped member read a known task ID without listing the shared board', async () => {
  const read = vi.fn(async () => ({ detail: 'Details the hub may share' }));
  render(board([], { shared: undefined }), { read, byId: true });
  await click('Find task');
  const form = document.querySelector('form')!;
  const input = form.querySelector('input')!;
  await act(async () => inputValue(input, 't-33'));
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(read).toHaveBeenCalledWith('p', 't-33');
  expect(document.querySelector('[data-board-task-dialog]')?.textContent).toContain('Details the hub may share');
  expect(button('Archive')).toBeUndefined();
});

it('sends a new task with dependencies, priority and labels after explicit submit', async () => {
  const edit = vi.fn(async () => {});
  render(board([task('t-1')]), { edit });
  await click('Add task');
  const form = document.querySelector('form')!;
  const title = form.querySelector('input')!;
  const [detail, labels] = form.querySelectorAll('textarea');
  const [priority, dependsOn] = form.querySelectorAll('select');
  await act(async () => {
    inputValue(title, 'Verify release');
    inputValue(detail!, 'Run the suite.');
    inputValue(labels!, 'release\nQA');
    priority!.value = '3';
    priority!.dispatchEvent(new Event('change', { bubbles: true }));
    dependsOn!.options[0]!.selected = true;
    dependsOn!.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(edit).not.toHaveBeenCalled();
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(edit).toHaveBeenCalledOnce();
  expect(edit).toHaveBeenCalledWith('p', { create: { title: 'Verify release', detail: 'Run the suite.', labels: ['release', 'QA'], priority: 3, dependsOn: ['t-1'] } }, expect.any(String));
});

it('adds a task inside To do from its column, where the hub keeps To do (ADR-0163 follow-up)', async () => {
  const edit = vi.fn(async () => {});
  // No To do on this hub (no board.stage.v1): only the board's Add task.
  render(board([task('t-1')]), { edit });
  expect(document.querySelector('[data-board-add-todo]')).toBeNull();
  // Not this window's to edit: nothing to add.
  render(board([task('t-1')]), { stage: true });
  expect(document.querySelector('[data-board-add-todo]')).toBeNull();
  render(board([task('t-1')]), { edit, stage: true });
  const add = document.querySelectorAll('[data-board-add-todo]');
  expect(add).toHaveLength(1);
  expect(add[0]!.closest('[data-column]')?.getAttribute('data-column')).toBe('todo');
  expect(add[0]!.getAttribute('aria-label')).toBe('Add a task to To do');
  await act(async () => (add[0] as HTMLElement).click());
  expect(document.querySelector('[data-board-task-dialog] h2')?.textContent).toBe('Add a task to To do');
  const form = document.querySelector('form')!;
  await act(async () => { inputValue(form.querySelector('input')!, 'Next up'); });
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(edit).toHaveBeenCalledWith('p', { create: { title: 'Next up', detail: '', labels: [], priority: 0, dependsOn: [], stage: 1 } }, expect.any(String));
});

it('sends the owner\'s edits of a machine\'s own board to that machine, only where it takes them (ADR-0163, t-6186, t-6360)', async () => {
  const command = vi.fn(async () => ({}));
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const signer = { device: { id: 'web-1', keys, publicKeyHex: '' }, hubSigned: true };
  const machine = machineBoardEditApi(command, new Set(['n1']), new Set(['n1', 'n3']), new Set(), signer);
  expect(machine('n2')).toBeUndefined();
  const api = machine('n1');
  expect(api).toBe(machine('n1'));
  expect(Object.keys(api ?? {}).sort()).toEqual(['edit', 'finish', 'stage']);
  await api?.edit?.('p', { reopen: { taskId: 't-3', stage: 1 } });
  expect(command).toHaveBeenLastCalledWith('n1', { boardEdit: { projectId: 'p', reopen: { taskId: 't-3', stage: 1 } } });
  // ADR-0163 Amendment B: a person's finish there carries this window's signature over that machine, project, task, target, claim and reason.
  await api?.finish?.('p', 't-4', 'review', 7, 'checked');
  const sent = (command.mock.lastCall as unknown as [string, { boardEdit: { projectId: string; finish: agora.v1.BoardTaskFinish.$Properties } }]);
  expect(sent[0]).toBe('n1');
  const { authorization, ...finish } = sent[1].boardEdit.finish;
  expect(finish).toEqual({ taskId: 't-4', target: agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_REVIEW, claimRevision: 7, reason: 'checked' });
  expect(authorization?.deviceId).toBe('web-1');
  const bytes = boardFinishMessage('n1', 'p', { taskId: 't-4', target: 'review', claimRevision: 7n, reason: 'checked' },
    { deviceId: 'web-1', nonce: authorization!.nonce!, expiresAtMs: Number(authorization!.expiresAtMs) });
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, authorization!.signature as BufferSource,
    bytes as BufferSource)).toBe(true);
  expect(Object.keys(machine('n3') ?? {}).sort()).toEqual(['finish']);
  // Without a device to sign with, no finish on a machine's board.
  const unsigned = machineBoardEditApi(command, new Set(['n1']), new Set(['n1', 'n3']));
  expect(Object.keys(unsigned('n1') ?? {}).sort()).toEqual(['edit', 'stage']);
  expect(unsigned('n3')).toBeUndefined();
});

it('says why a machine refused a person\'s finish, and that an older hub must be updated (ADR-0163 Amendment B)', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const refused = vi.fn(async () => { throw { code: 'approval.signature_invalid', params: { approval_id: 'board.finish' } }; });
  const said = async (hubSigned: boolean) => {
    const finish = machineBoardEditApi(refused, new Set(), new Set(['n1']), new Set(), { device, hubSigned })('n1')!.finish!;
    return finish('p', 't-1', 'done', 0, '').then(() => 'sent', boardEditError);
  };
  expect(await said(true)).toBe('board-task-finish-signature');
  expect(await said(false)).toBe('board-task-finish-hub-old');
  expect(boardEditError({ code: 'auth.forbidden' })).toBe('board-task-forbidden');
  for (const key of ['board-task-finish-signature', 'board-task-finish-hub-old']) expect(t(key), key).not.toBe(key);
});

it('moves and adds cards on a machine\'s own board that takes the owner\'s edits, and nothing else there (ADR-0163, t-6186)', async () => {
  const edit = vi.fn(async () => {});
  const finish = vi.fn(async () => {});
  const machine = vi.fn((nodeId: string): BoardEditApi | undefined => (nodeId === 'n1' ? { edit, stage: true } : undefined));
  saveLanePrefs('n1:p', { 'col:done': { fold: false } });
  const own = (writer: string) => board([task('t-1'), task('t-2', { status: 'done' })], { shared: false, writer: { id: writer, name: writer } });
  // The hub's own edits never reach a machine's board, and a machine that does not take them shows none.
  const draw = (model: BoardModel, api: BoardEditApi) =>
    act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={model} /><ContextMenuHost /></BoardEditContext.Provider>));
  draw(own('n2'), { edit, stage: true, finish, machine });
  expect(document.querySelector('[data-column="todo"]')).toBeNull();
  expect(document.querySelector('[data-board-add-todo]')).toBeNull();
  draw(own('n1'), { edit, stage: true, finish, machine });
  expect(machine).toHaveBeenLastCalledWith('n1');
  expect(document.querySelector('[data-column="todo"]')).not.toBeNull();
  // No details there: its Archive and history are the hub's.
  expect(button('Details for Task t-1')).toBeUndefined();
  const menu = async (id: string) => {
    act(() => { document.querySelector(`[data-task-id="p/${id}"]`)?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 9, clientY: 9 })); });
    return [...document.body.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')];
  };
  const pick = async (id: string, label: string) => {
    const open = (items: HTMLElement[], name: string) => items.find(b => b.textContent?.startsWith(name));
    const move = open(await menu(id), 'Move to');
    if (!move) throw new Error(`No Move to for ${id}`);
    act(() => move.click());
    const item = open([...document.body.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')], label);
    if (!item) throw new Error(`No ${label} for ${id}`);
    await act(async () => item.click());
    act(() => closeContextMenu());
  };
  await pick('t-1', 'To do');
  expect(edit).toHaveBeenLastCalledWith('p', { change: { taskId: 't-1', stage: 1 } });
  await pick('t-2', 'To do');
  expect(edit).toHaveBeenLastCalledWith('p', { reopen: { taskId: 't-2', stage: 1 } });
  expect(finish).not.toHaveBeenCalled();
  await act(async () => (document.querySelector('[data-board-add-todo]') as HTMLElement).click());
  const form = document.querySelector('form')!;
  await act(async () => { inputValue(form.querySelector('input')!, 'Next up'); });
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(edit).toHaveBeenLastCalledWith('p', { create: { title: 'Next up', detail: '', labels: [], priority: 0, dependsOn: [], stage: 1 } }, expect.any(String));
});

it('reads a card of a machine\'s own board from that machine, for whoever the hub lets read it there (ADR-0163, t-6381)', async () => {
  const command = vi.fn(async () => ({ taskRead: { detail: 'Read it on the machine' } }));
  const machine = machineBoardEditApi(command, new Set(['n1']), new Set(), new Set(['n1', 'n2']));
  expect(machine('n3')).toBeUndefined();
  expect(Object.keys(machine('n1') ?? {}).sort()).toEqual(['edit', 'read', 'stage']);
  // A machine that reads but whose edits are not the window's (a member's, or one not offering `board.stage.v1`): reading only.
  expect(Object.keys(machine('n2') ?? {}).sort()).toEqual(['read']);
  await expect(machine('n2')?.read?.('p', 't-4')).resolves.toEqual({ detail: 'Read it on the machine' });
  expect(command).toHaveBeenLastCalledWith('n2', { taskRead: { projectId: 'p', taskId: 't-4' } });
});

// ADR-0195 (t-12065): a machine that offers `board.review_deps.v1` keeps the hub's rule on its own board, so Accept waits there too.
it('tells a card of a machine\'s own board that the machine keeps the review-dependency rule (t-12065)', () => {
  const command = vi.fn(async () => ({}));
  const machine = machineBoardEditApi(command, new Set(['n1']), new Set(), new Set(['n1', 'n2']), undefined, new Set(['n1']));
  expect(machine('n1')?.reviewDeps).toBe(true);
  expect(machine('n2')?.reviewDeps).toBeUndefined();
  expect(machineBoardEditApi(command, new Set(['n1']))('n1')?.reviewDeps).toBeUndefined();
});

it('waits for a review where the task says so, or where it waits and its keeper keeps the rule (t-12065)', () => {
  expect(waitsForReview({ waitsOnReview: true }, undefined)).toBe(true);
  expect(waitsForReview({ waits: true }, { reviewDeps: true })).toBe(true);
  expect(waitsForReview({ waits: true }, {})).toBe(false);
  expect(waitsForReview({ waits: true }, undefined)).toBe(false);
  expect(waitsForReview(undefined, { reviewDeps: true })).toBe(false);
  expect(waitsForReview({}, { reviewDeps: true })).toBe(false);
});

it('opens a card of a machine\'s own board read-only: its detail from that machine, and none of the hub board\'s actions (ADR-0163, t-6381)', async () => {
  const read = vi.fn(async () => ({ detail: 'Fix the parser', dependsOn: ['t-2'], claimRevision: 4 }));
  const edit = vi.fn(async () => {});
  const takeBack = vi.fn(async () => {});
  const finish = vi.fn(async () => {});
  const machine = vi.fn((nodeId: string): BoardEditApi | undefined => (nodeId === 'n1' ? { read, edit, stage: true, finish } : undefined));
  const own = board([task('t-1', { status: 'claimed', owner: 'n1/agent-2', ownerId: 'n1/agent-2' }), task('t-2')], { shared: false, writer: { id: 'n1', name: 'n1' } });
  render(own, { read: vi.fn(), edit, takeBack, finish, stage: true, machine });
  await click('Details for Task t-1');
  expect(read).toHaveBeenCalledWith('p', 't-1');
  expect(document.querySelector('[data-board-task-dialog]')?.textContent).toContain('Fix the parser');
  for (const name of ['Edit task', 'Archive', 'Take back', 'Move up', 'Move down', 'Mark done']) expect(button(name), name).toBeUndefined();
  expect(edit).not.toHaveBeenCalled();
  expect(takeBack).not.toHaveBeenCalled();
  expect(finish).not.toHaveBeenCalled();
});

it('moves against the whole backlog and archives only after confirmation', async () => {
  const edit = vi.fn(async () => {});
  const read = vi.fn(async () => ({ detail: 'Keep this description' }));
  const rows = [task('t-1'), task('t-2', { fields: { rank: 100, labels: ['QA, Linux'] } }), task('t-3')];
  render(board(rows), { read, edit });
  await click('Details for Task t-2');
  await click('Move down');
  expect(edit).toHaveBeenLastCalledWith('p', { place: { taskId: 't-2', beforeTaskId: 't-3' } });
  await click('Edit task');
  const form = document.querySelector('form')!;
  const title = form.querySelector('input')!;
  await act(async () => inputValue(title, 'Changed title'));
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(edit).toHaveBeenLastCalledWith('p', { change: { taskId: 't-2', title: 'Changed title' } });
  await click('Archive');
  expect(edit).toHaveBeenCalledTimes(2);
  await click('Archive');
  expect(edit).toHaveBeenLastCalledWith('p', { archive: { taskId: 't-2', archived: true } });
});

it('takes back the confirmed claim revision and carries it to a replacement dispatch', async () => {
  const owner = candidate('a/owner', 'a');
  const other = candidate('b/other', 'b');
  const give: GiveApi = { agents: [owner, other], online: new Set(['a', 'b']), replacementNodes: new Set(['a', 'b']), machines: [], send: vi.fn() };
  const read = vi.fn(async () => ({ detail: 'Work', claimRevision: 72 }));
  const takeBack = vi.fn(async () => {});
  render(board([task('t-1', { status: 'claimed', owner: owner.name, ownerId: owner.id })]), { read, takeBack }, give);
  await click('Details for Task t-1');
  await click('Give to another agent');
  const picked = giveAsk.get();
  expect(picked?.replacement).toEqual({ ownerId: owner.id, revision: 72 });
  expect(giveRequest(other, picked!)).toEqual({ node: 'b', body: { taskDispatch: {
    taskId: 't-1', projectId: 'p', agentId: 'other', byUser: '', replaceClaimRevision: 72,
  } } });
  await click('Take back');
  expect(takeBack).not.toHaveBeenCalled();
  await click('Take back');
  expect(takeBack).toHaveBeenCalledWith('p', 't-1', 72);
});

it.each(['routed', 'ordinary', 'other-version', 'giving', 'message-only', 'before-check', 'message-move', 'wait-back', 'give-before-wait-back', 'review-decision', 'wait-back-message'])('explains an explicit return route only on its own run (%s)', async (mode) => {
  const flow = { ...LEAD_DEV_REVIEW, steps: LEAD_DEV_REVIEW.steps.map(s =>
    s.kind === 'wait' && mode !== 'ordinary' ? { ...s, givenBack: { to: mode === 'message-only' ? 8 : 5 } } : s) };
  if (mode === 'wait-back' || mode === 'wait-back-message' || mode === 'give-before-wait-back' || mode === 'review-decision') {
    flow.steps[2] = { id: 'wait-developer', kind: 'wait',
      on: mode === 'review-decision' ? 'review_decided' : 'given_back', next: { to: mode === 'wait-back-message' ? 8 : 5 } };
  }
  if (mode === 'message-move') {
    flow.steps.push({ kind: 'message', id: 'notice', to: { leader: true }, text: 'Ready', next: { to: 10 } },
      { kind: 'move', id: 'moving', column: 'doing', next: { to: 2 } });
  }
  const stepId = mode === 'giving' || mode === 'give-before-wait-back' ? 'give-developer' : mode === 'message-move' ? 'notice'
    : mode === 'before-check' ? 'tests' : 'wait-developer';
  const source = fixedFlowSource('p', Date.now(), { flow });
  const held = task('t-1', { status: 'claimed', owner: 'A', ownerId: 'n/a', flowRun: {
    name: flow.name, sha: mode === 'other-version' ? 'ff'.repeat(32) : source.flow('p')!.sha,
    state: stepId === 'wait-developer' ? 'waiting' : 'running', stepId, loopCount: 0,
  } });
  const api = { read: async () => ({ detail: '', claimRevision: 42 }), takeBack: vi.fn(async () => {}) };
  act(() => root.render(<FlowContext.Provider value={source}><BoardEditContext.Provider value={api}>
    <BoardColumns board={board([held])} />
  </BoardEditContext.Provider></FlowContext.Provider>));
  await click('Details for Task t-1');
  await click('Take back');
  const dialog = document.querySelector('[data-board-task-dialog]')!;
  if (mode === 'message-only' || mode === 'wait-back-message') {
    expect(dialog.textContent).toContain('Backlog');
    expect(dialog.textContent).toContain('Tell the leader');
    expect(dialog.textContent).not.toContain('may assign');
  } else if (['routed', 'giving', 'message-move', 'wait-back', 'give-before-wait-back'].includes(mode)) {
    expect(dialog.textContent).toContain('Give it to Reviewer (6)');
    expect(dialog.textContent).not.toContain('return it to Backlog');
  } else expect(dialog.textContent).toContain(t('board-task-take-back-confirm'));
  expect(api.takeBack).not.toHaveBeenCalled();
});

it('hides confirmation when a newer claim arrives while the panel is open', async () => {
  const read = vi.fn(async () => ({ claimRevision: 10 })).mockResolvedValueOnce({ claimRevision: 9 });
  const takeBack = vi.fn(async () => {});
  const api = { read, takeBack };
  const row = task('t-1', { status: 'claimed', ownerId: 'n/a', historyPos: 1 });
  render(board([row]), api);
  await click('Details for Task t-1');
  await click('Take back');
  render(board([{ ...row, historyPos: 2 }]), api);
  await act(async () => {});
  expect(button('Take back')).toBeUndefined();
  expect(document.querySelector('[data-board-task-dialog]')?.textContent).toContain(t('board-task-claim-changed'));
  expect(takeBack).not.toHaveBeenCalled();
});

it('uses rank, priority and stable age for open tasks and can filter their labels', () => {
  const rows = [
    task('old', { fields: { priority: 2, labels: ['QA'] } }),
    task('ranked', { fields: { rank: 100, labels: ['QA'] } }),
    task('urgent', { fields: { priority: 4, labels: ['Release'] } }),
    task('new', { fields: { priority: 2, labels: ['qa'] } }),
  ];
  expect(choreTasks(rows, ALL_TASKS).map(row => row.taskId)).toEqual(['ranked', 'urgent', 'old', 'new']);
  expect(choreTasks(rows, { ...ALL_TASKS, label: 'qa', priority: 2 }).map(row => row.taskId)).toEqual(['old', 'new']);
  expect(choreTasks(rows, { ...ALL_TASKS, text: 'release' }).map(row => row.taskId)).toEqual(['urgent']);
});

it('uses the owner lifecycle, claim time and locked files to mark assignments that need attention', () => {
  const now = 60 * 60 * 1000;
  const idle = task('t-1', { status: 'claimed', ownerSince: 100, ownerState: 'idle' });
  expect(taskIsStale(idle, now)).toBe(true);
  expect(taskIsStale({ ...idle, claimAt: now - 500 }, now)).toBe(false);
  expect(taskIsStale({ ...idle, held: ['locked.rs'] }, now)).toBe(false);
  expect(taskIsStale({ ...idle, ownerEnded: true }, now)).toBe(true);
  expect(taskIsStale({ ...idle, ownerState: 'needs-you', ownerReportedState: 'needs-you', held: ['locked.rs'] }, now)).toBe(true);
  expect(taskIsStale({ ...idle, ownerState: 'needs-you', ownerReportedState: 'working' }, now)).toBe(false);
});

it('shows only a known return reason on a failed assignment or take-back', async () => {
  const K = agora.v1.TaskHistoryKind;
  const failed = K.TASK_HISTORY_KIND_DISPATCH_FAILED;
  const changed = agora.v1.DispatchFailureReason.DISPATCH_FAILURE_REASON_LEADER_CHANGED;
  const read = vi.fn(async () => ({
    detail: '',
    history: [
      { kind: failed, reason: changed },
      { kind: failed, reason: agora.v1.DispatchFailureReason.DISPATCH_FAILURE_REASON_NOT_DELIVERED },
      { kind: K.TASK_HISTORY_KIND_TAKEN_BACK, reason: changed },
      { kind: failed },
      { kind: failed, reason: 99 as agora.v1.DispatchFailureReason },
      { kind: K.TASK_HISTORY_KIND_CREATED, reason: changed },
    ],
  }));
  render(board([task('t-1')], { shared: undefined }), { read });
  await click('Details for Task t-1');
  const labels = Array.from(document.querySelectorAll('[data-board-task-dialog] ol li strong'), el => el.textContent);
  expect(labels).toEqual([
    'Open again · leader changed', 'Agora restarted before the agent was told', 'Open again · leader changed',
    'Assignment failed', 'Assignment failed', 'Created',
  ]);
});

it('falls back to the board when the task detail opener is still mounted but disabled', async () => {
  const b = board([]);
  const draw = (open: boolean) => <div data-board-focus="" tabIndex={-1}>
    <button disabled={open}>Find a task</button>
    {open && <BoardTaskDialog board={b} lookup api={{}} onClose={() => {}}
      returnFocus={host.querySelector('button') ?? undefined} fallbackFocus={() => host.querySelector('[data-board-focus]')} />}
  </div>;
  act(() => root.render(draw(false)));
  const opener = host.querySelector('button')!;
  opener.focus();
  act(() => root.render(draw(true)));
  expect(opener.disabled).toBe(true);
  act(() => root.render(<div data-board-focus="" tabIndex={-1}><button disabled>Find a task</button></div>));
  expect(opener.isConnected).toBe(true);
  await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('[data-board-focus]')));
});

it('resets TaskDetails busy and ignores stale onClose when taskId changes while action is in flight', async () => {
  let resolveFirst!: () => void;
  const edit = vi.fn().mockImplementationOnce(() => new Promise<void>(res => { resolveFirst = res; }));
  const onClose = vi.fn();
  const t1 = task('t1');
  const t2 = task('t2');
  const b = board([t1, t2]);

  await act(async () => { root.render(<BoardTaskDialog board={b} task={t1} api={{ edit }} onClose={onClose} />); });
  const archiveOpen = [...document.body.querySelectorAll<HTMLButtonElement>('[data-board-task-dialog] button')].find(x => x.textContent === 'Archive')!;
  await act(async () => { archiveOpen.click(); });
  const archiveConfirm = [...document.body.querySelectorAll<HTMLButtonElement>('[data-board-task-dialog] button')].find(x => x.textContent === 'Archive')!;
  await act(async () => { archiveConfirm.click(); });
  expect(edit).toHaveBeenCalledTimes(1);

  await act(async () => { root.render(<BoardTaskDialog board={b} task={t2} api={{ edit }} onClose={onClose} />); });
  const archiveT2 = [...document.body.querySelectorAll<HTMLButtonElement>('[data-board-task-dialog] button')].find(x => x.textContent === 'Archive')!;
  expect(archiveT2.disabled).toBe(false);

  await act(async () => { resolveFirst(); });
  expect(onClose).not.toHaveBeenCalled();
});

it('resets TaskEditor busy state and ignores stale edit completion when projectId changes', async () => {
  let resolveStale!: () => void;
  const edit = vi.fn()
    .mockImplementationOnce(() => new Promise<void>(r => { resolveStale = r; }))
    .mockImplementationOnce(async () => {});
  const onClose = vi.fn();

  await act(async () => { root.render(<BoardTaskDialog board={board([], { projectId: 'proj-a' })} api={{ edit }} onClose={onClose} />); });
  const titleInput = document.body.querySelector<HTMLInputElement>('[data-board-task-dialog] input')!;
  await act(async () => { inputValue(titleInput, 'Task A'); });
  const form = document.body.querySelector<HTMLFormElement>('[data-board-task-dialog] form')!;
  await act(async () => { form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
  expect(edit).toHaveBeenCalledTimes(1);

  await act(async () => { root.render(<BoardTaskDialog board={board([], { projectId: 'proj-b' })} api={{ edit }} onClose={onClose} />); });
  await act(async () => { resolveStale(); });
  expect(onClose).not.toHaveBeenCalled();

  const form2 = document.body.querySelector<HTMLFormElement>('[data-board-task-dialog] form')!;
  // Project B starts empty. Never submit the first project's title to the second one.
  expect(form2.querySelector('input')!.value).toBe('');
  act(() => inputValue(form2.querySelector('input')!, 'Task B'));
  await act(async () => { form2.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
  expect(edit).toHaveBeenCalledTimes(2);
  expect(onClose).toHaveBeenCalledTimes(1);
});

// F518905: while a new task's save is on its way, Escape and a click outside do not close the editor; Cancel does, and a failure after it is
// said on the board until dismissed (and forgotten with the drafts at a sign-out).
it('keeps the task editor open while its save is on its way, except by Cancel, and says a failure after Cancel on the board', async () => {
  let fail: (e: unknown) => void = () => {};
  const edit = vi.fn(() => new Promise<void>((_, reject) => { fail = reject; }));
  render(board([task('t-1')]), { edit });
  await click('Add task');
  const form = document.querySelector('form')!;
  await act(async () => { inputValue(form.querySelector('input')!, 'Verify release'); });
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  expect(edit).toHaveBeenCalledOnce();
  const dialog = () => document.querySelector('[data-board-task-dialog]');
  await act(async () => { dialog()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  expect(dialog()).not.toBeNull();
  // The dialog listens for a press outside from its next turn on (Radix registers it in a timeout).
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0));
    // jsdom has no PointerEvent: a MouseEvent with the pointer's fields is what React and Radix read (menuInDialog.test.tsx).
    const press = new MouseEvent('pointerdown', { bubbles: true, cancelable: true, button: 0 });
    Object.defineProperty(press, 'pointerType', { value: 'mouse' });
    document.body.dispatchEvent(press);
  });
  expect(dialog()).not.toBeNull();
  await click('Cancel');
  expect(dialog()).toBeNull();
  await act(async () => { fail({ code: 'rate.limited' }); for (let i = 0; i < 5; i++) await Promise.resolve(); });
  const notice = document.querySelector('[data-board-late-edits]');
  expect(notice?.textContent).toContain('“Verify release” was not added');
  await click('Dismiss');
  expect(document.querySelector('[data-board-late-edits]')).toBeNull();
});

it('leaves no late failure of one person to the next after the drafts were forgotten (F518905)', async () => {
  let fail: (e: unknown) => void = () => {};
  const edit = vi.fn(() => new Promise<void>((_, reject) => { fail = reject; }));
  render(board([task('t-1')]), { edit });
  await click('Add task');
  const form = document.querySelector('form')!;
  await act(async () => { inputValue(form.querySelector('input')!, 'Private plan'); });
  await act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  await click('Cancel');
  clearReloadDrafts();
  await act(async () => { fail({ code: 'rate.limited' }); for (let i = 0; i < 5; i++) await Promise.resolve(); });
  expect(document.querySelector('[data-board-late-edits]')).toBeNull();
});

it('keeps the listed assignment visible when the detail reader cannot find the task', async () => {
  const read = vi.fn().mockRejectedValueOnce({ code: 'task.not_found' }).mockResolvedValue({ detail: 'Recovered' });
  render(board([task('t-1', { status: 'claimed', owner: 'Violet' })]), { read });
  await click('Details for Task t-1');
  const dialog = document.querySelector('[data-board-task-dialog]')!;
  expect(dialog.textContent).toContain('Task t-1');
  expect(dialog.textContent).toContain('Violet');
  expect(dialog.textContent).toContain('Doing');
  expect(dialog.querySelector('[role=alert]')?.textContent).toBe('Could not load task details.');
  await click(t('board-task-retry'));
  expect(dialog.textContent).toContain('Recovered');
  expect(dialog.querySelector('[role=alert]')).toBeNull();
});

// t-16645: a project on one machine, whose agents' board only that machine holds: the hub lists the card and has no words of it.
it.each(['en', 'tr'] as const)('says that a project on one machine keeps its task there, with nothing to try again, in %s', async language => {
  await setLanguage(language);
  try {
    const read = vi.fn(async () => { throw { code: 'task.not_found' }; });
    render(board([task('t-1', { status: 'claimed', owner: 'Violet' })], { shared: undefined }), { read });
    await click(t('board-task-details-for', { title: 'Task t-1' }));
    const dialog = document.querySelector('[data-board-task-dialog]')!;
    expect(dialog.querySelector('[data-task-kept]')?.textContent).toBe(t('board-task-kept-on-machine'));
    expect(dialog.textContent).toContain('Violet');
    expect(dialog.querySelector('[role=alert]')).toBeNull();
    expect([...dialog.querySelectorAll('button')].map(b => b.textContent)).not.toContain(t('board-task-retry'));
  } finally { await setLanguage('en'); }
});

it('keeps today’s words and Try again for any other failure on such a project', async () => {
  const read = vi.fn(async () => { throw { code: 'board.unavailable' }; });
  render(board([task('t-1')], { shared: undefined }), { read });
  await click('Details for Task t-1');
  const dialog = document.querySelector('[data-board-task-dialog]')!;
  expect(dialog.querySelector('[data-task-kept]')).toBeNull();
  expect(dialog.querySelector('[role=alert]')).not.toBeNull();
  expect([...dialog.querySelectorAll('button')].map(b => b.textContent)).toContain(t('board-task-retry'));
});

it.each(['en', 'tr'] as const)('says to wait before reading a rate-limited task again in %s', async language => {
  const read = vi.fn(async () => { throw { code: 'rate.limited', params: { limit: '60' } }; });
  render(board([task('t-1')]), { read });
  const open = button('Details for Task t-1')!;
  setLanguage(language);
  await act(async () => { open.click(); });
  const alert = document.querySelector('[data-board-task-dialog] [role="alert"]');
  expect(alert?.textContent).toContain(t('refused-rate'));
  expect(alert?.textContent).toContain(t('refused-try-again'));
});

it('returns from Details to the card control that opened the keyboard menu', async () => {
  const read = async () => ({ detail: '', history: [] });
  act(() => root.render(<BoardEditContext.Provider value={{ read }}>
    <BoardColumns board={board([task('t-1')])} /><ContextMenuHost />
  </BoardEditContext.Provider>));
  const title = host.querySelector<HTMLButtonElement>('[data-task-select]')!;
  act(() => {
    title.focus();
    title.dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, bubbles: true, cancelable: true }));
  });
  const details = [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find(item => item.textContent?.startsWith('Details'));
  expect(details).toBeDefined();
  await act(async () => details!.click());
  const close = document.querySelector<HTMLButtonElement>('[data-board-task-dialog] [aria-label="Close"]')!;
  await act(async () => close.click());
  await vi.waitFor(() => expect(document.activeElement === title).toBe(true));
});

describe('unfinished task text stays in this window', () => {
  afterEach(() => clearReloadDrafts());
  const form = () => document.querySelector<HTMLFormElement>('[data-board-task-dialog] form')!;
  const description = () => form().querySelector('textarea')!;
  const leave = async () => {
    await act(async () => { form().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
    expect(form()).toBeNull();
  };

  it('brings back an unfinished task, until Undo or an explicit Cancel', async () => {
    const edit = vi.fn(async () => {});
    render(board([]), { edit });
    await click('Add task');
    act(() => inputValue(description(), 'A note\nwith two lines'));
    await leave();
    await click('Add task');
    expect(description().value).toBe('A note\nwith two lines');
    await click('Undo');
    expect(description().value).toBe('');
    act(() => inputValue(description(), 'Cancel me'));
    await click('Cancel');
    await click('Add task');
    expect(description().value).toBe('');
    expect(edit).not.toHaveBeenCalled();
  });

  it('keeps unsaved text separate from a newer description and never writes it back automatically', async () => {
    let text = 'Original';
    const edit = vi.fn(async () => {});
    render(board([task('t-1')]), { edit, read: async () => ({ detail: text }) });
    await click('Details for Task t-1');
    await click('Edit task');
    act(() => inputValue(description(), 'Mine'));
    await leave();
    text = 'Newer';
    await click('Details for Task t-1');
    if (!form()) await click('Edit task');
    expect(description().value).toBe('Mine');
    expect(form().querySelector<HTMLButtonElement>('button[type=submit]')!.disabled).toBe(true);
    await click('Undo');
    expect(description().value).toBe('Newer');
    expect(edit).not.toHaveBeenCalled();
  });

  it('forgets a draft on Lock and never carries it into another project or column', async () => {
    const draw = async (projectId: string, todo = false) => {
      await act(async () => root.render(<BoardTaskDialog board={board([], { projectId })} todo={todo} api={{ edit: async () => {} }} onClose={() => {}} />));
    };
    await draw('a');
    act(() => inputValue(description(), 'Only a'));
    await draw('b');
    expect(description().value).toBe('');
    await draw('a', true);
    expect(description().value).toBe('');
    await draw('a');
    expect(description().value).toBe('Only a');
    clearReloadDrafts();
    await draw('b');
    await draw('a');
    expect(description().value).toBe('');
  });
});

describe('a new task asked for again is the same request (ADR-0208)', () => {
  afterEach(() => clearReloadDrafts());
  const lost = { code: 'node.offline', unanswered: true };
  const refused = { code: 'board.full' };
  const setup = (answers: unknown[]) => {
    const keys: string[] = [];
    const edit = vi.fn(async (_project: string, _edit: unknown, key?: string) => { keys.push(key ?? ''); const answer = answers.shift(); if (answer) throw answer; });
    const open = async () => { await act(async () => root.render(<BoardTaskDialog board={board([])} api={{ edit }} onClose={() => root.render(null)} />)); };
    const title = (value: string) => act(() => inputValue(document.querySelector<HTMLInputElement>('[data-board-task-dialog] form input')!, value));
    const leave = async () => { await act(async () => { document.querySelector('[data-board-task-dialog] form')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); }); };
    return { keys, open, title, leave };
  };

  it('keeps its key after a lost answer, when the window was closed and opened too', async () => {
    const { keys, open, title, leave } = setup([lost, lost, refused]);
    await open();
    title('Release');
    await click('Add task');
    await click('Add task');
    await leave();
    await open();
    // A refusal of the repeat does not say what became of the first one.
    await click('Add task');
    await click('Add task');
    expect(keys).toHaveLength(4);
    expect(keys[0]).not.toBe('');
    expect(new Set(keys).size).toBe(1);
  });

  it('is a new request when the text changed, after a refusal, and after Undo', async () => {
    const { keys, open, title, leave } = setup([lost, refused, lost]);
    await open();
    title('Release');
    await click('Add task');
    title('Release notes');
    await click('Add task');
    await click('Add task');
    await leave();
    await open();
    await click('Undo');
    title('Release notes');
    await click('Add task');
    expect(keys).toHaveLength(4);
    expect(new Set(keys).size).toBe(4);
  });

  it('sends the key to the hub and to a machine, and none with another edit', async () => {
    const command = vi.fn(async () => ({}));
    const hub = boardEditApi(command, [BOARD_EDIT_CAPABILITY], 'owner');
    await hub.edit?.('p', { create: { title: 'A' } }, 'k');
    expect(command).toHaveBeenLastCalledWith('', { boardEdit: { projectId: 'p', create: { title: 'A' } } }, 'k');
    await hub.edit?.('p', { archive: { taskId: 't-1' } });
    expect(command).toHaveBeenLastCalledWith('', { boardEdit: { projectId: 'p', archive: { taskId: 't-1' } } });
  });
});

describe('a task’s words over a page the phone dropped', () => {
  afterEach(() => { clearReloadDrafts(); sessionStorage.clear(); });
  /** The page goes as it is, and another takes its place: memory gone, the tab's record left. */
  const dropped = async () => {
    window.dispatchEvent(new Event('pagehide'));
    const record = sessionStorage.getItem('agora.reloadDrafts.v1');
    window.dispatchEvent(new Event('pageshow'));
    clearReloadDrafts();
    await act(async () => root.render(null));
    clearReloadDrafts();
    if (record) sessionStorage.setItem('agora.reloadDrafts.v1', record);
  };
  const words = () => document.querySelector<HTMLTextAreaElement>('[data-board-task-dialog] textarea')!;
  const titleField = () => document.querySelector<HTMLInputElement>('[data-board-task-dialog] form input')!;
  type Api = Parameters<typeof BoardTaskDialog>[0]['api'];
  const open = async (api: Api, more: Partial<Parameters<typeof BoardTaskDialog>[0]> = {}, b = board([task('t-1')])) => {
    await act(async () => root.render(<BoardTaskDialog board={b} api={api} onClose={() => root.render(null)} {...more} />));
  };

  it('brings back a new task, typed or just closed, and nothing after Cancel', async () => {
    const api = { edit: vi.fn(async () => {}) };
    await open(api);
    act(() => inputValue(titleField(), 'Release'));
    await dropped();
    await open(api);
    expect(titleField().value).toBe('Release');
    expect(document.querySelector('[data-task-draft]')!.textContent).toContain('haven’t been saved');
    await click('Close');
    await dropped();
    await open(api);
    expect(titleField().value).toBe('Release');
    await click('Cancel');
    await dropped();
    await open(api);
    expect(titleField().value).toBe('');
    expect(api.edit).not.toHaveBeenCalled();
  });

  it('brings back a task that was on its way as one that may be there, under the same request', async () => {
    const keys: (string | undefined)[] = [];
    let answer: (() => void) | undefined;
    const edit = vi.fn((_p: string, _e: unknown, key?: string) => { keys.push(key); return new Promise<void>((done) => { answer = done; }); });
    await open({ edit });
    act(() => inputValue(titleField(), 'Release'));
    await click('Add task');
    await dropped();
    await open({ edit });
    expect(document.querySelector('[data-task-draft]')!.textContent).toContain('Check the board');
    await click('Add task');
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
    // The answer comes: nothing is offered again.
    await act(async () => answer!());
    await dropped();
    await open({ edit });
    expect(titleField().value).toBe('');
  });

  it('offers nothing again when the answer comes while the window is hidden', async () => {
    let answer: (() => void) | undefined;
    const api = { edit: () => new Promise<void>((done) => { answer = done; }) };
    const seen = vi.spyOn(document, 'visibilityState', 'get');
    try {
      await open(api);
      act(() => inputValue(titleField(), 'Release'));
      await click('Add task');
      seen.mockReturnValue('hidden');
      document.dispatchEvent(new Event('visibilitychange'));
      expect(sessionStorage.getItem('agora.reloadDrafts.v1')).toContain('Release');
      await act(async () => answer!());
      expect(sessionStorage.getItem('agora.reloadDrafts.v1')).toBeNull();
    } finally { seen.mockRestore(); document.dispatchEvent(new Event('visibilitychange')); }
  });

  it('brings back an edit against the task it began from, and drops one that was saved after all', async () => {
    let text = 'Original';
    const edit = vi.fn(async () => {});
    const api = { edit, read: async () => ({ detail: text }) };
    const b = board([task('t-1')]);
    const editIt = async () => { await open(api, { task: b.tasks[0] }, b); await click('Edit task'); };
    await editIt();
    act(() => inputValue(words(), 'Mine'));
    await dropped();
    text = 'Newer';
    await open(api, { task: b.tasks[0] }, b);
    expect(document.body.textContent).toContain('You have a draft in this window');
    await click('Edit task');
    expect(words().value).toBe('Mine');
    expect(document.querySelector('[data-task-draft]')!.textContent).toContain('changed elsewhere');
    expect(document.querySelector<HTMLButtonElement>('[data-board-task-dialog] button[type=submit]')!.disabled).toBe(true);
    await dropped();
    text = 'Mine';
    await open(api, { task: b.tasks[0] }, b);
    expect(document.body.textContent).not.toContain('You have a draft in this window');
    await click('Edit task');
    expect(document.querySelector('[data-task-draft]')).toBeNull();
    expect(edit).not.toHaveBeenCalled();
  });

  it('brings back the note of a finish, also one on its way', async () => {
    const b = board([task('t-1')]);
    const api = { read: async () => ({ detail: 'Details' }), finish: () => new Promise<void>(() => {}) };
    await open(api, { task: b.tasks[0], intent: 'send-to-review' }, b);
    act(() => inputValue(words(), 'Please check the labels'));
    await dropped();
    await open(api, { task: b.tasks[0], intent: 'send-to-review' }, b);
    expect(words().value).toBe('Please check the labels');
    await click('Send to review');
    await dropped();
    await open(api, { task: b.tasks[0], intent: 'send-to-review' }, b);
    expect(words().value).toBe('Please check the labels');
    expect(document.querySelector('[data-task-draft]')!.textContent).toContain('Check the board');
  });
});

it('keeps the unfinished review note with its task and action only', async () => {
  const b = board([task('t-1')]);
  const finish = vi.fn(async () => {});
  const read = async () => ({ detail: 'Details' });
  const open = async (intent: 'mark-done' | 'send-to-review') => {
    await act(async () => root.render(<BoardTaskDialog board={b} task={b.tasks[0]} api={{ read, finish }}
      intent={intent} onClose={() => root.render(null)} />));
    return document.querySelector<HTMLTextAreaElement>('[data-board-task-dialog] textarea')!;
  };
  const note = await open('send-to-review');
  act(() => inputValue(note, 'Please check the labels'));
  await click('Close');
  expect((await open('mark-done')).value).toBe('');
  await click('Close');
  expect((await open('send-to-review')).value).toBe('Please check the labels');
  await click('Undo');
  await click('Close');
  expect((await open('send-to-review')).value).toBe('');
  expect(finish).not.toHaveBeenCalled();
});

it.each([
  { error: { code: 'node.timeout' }, uncertain: true },
  { error: { code: 'node.offline', unanswered: true }, uncertain: true },
  { error: { code: 'auth.forbidden' }, uncertain: false },
])('remembers the outcome of $error.code when reopening a new task or review note', async ({ error, uncertain }) => {
  const b = board([task('t-1')]);
  const send = vi.fn(async () => { throw error; });
  const api = { read: async () => ({ detail: 'Details' }), edit: send, finish: send };
  for (const review of [false, true]) {
    const open = async () => {
      await act(async () => root.render(<BoardTaskDialog board={b} task={review ? b.tasks[0] : undefined}
        api={api} intent={review ? 'send-to-review' : undefined} onClose={() => root.render(null)} />));
      return document.querySelector<HTMLTextAreaElement>('[data-board-task-dialog] textarea')!;
    };
    const field = await open();
    act(() => {
      if (!review) inputValue(document.querySelector('form input')!, 'Release');
      inputValue(field, 'Please check the labels');
    });
    await click(review ? 'Send to review' : 'Add task');
    expect(send).toHaveBeenCalledTimes(1);
    await act(async () => { field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
    expect(field.isConnected).toBe(false);
    expect((await open()).value).toBe('Please check the labels');
    const words = document.querySelector('[data-task-draft]')!.textContent;
    expect(words).toContain(uncertain ? 'Check the board' : 'They haven’t been saved');
    if (uncertain) expect(words).not.toContain('haven’t been saved');
    expect(send).toHaveBeenCalledTimes(1);
    await click('Cancel');
    send.mockClear();
  }
});

it('keeps the task dialog in the visible area above a keyboard and restores the normal layout', async () => {
  const view = Object.assign(new EventTarget(), { width: 844, height: 390, offsetTop: 0, scale: 1 });
  vi.stubGlobal('visualViewport', view);
  const resize = (height: number, offsetTop: number) => act(() => {
    Object.assign(view, { height, offsetTop });
    view.dispatchEvent(new Event('resize'));
  });
  await act(async () => { root.render(<BoardTaskDialog board={board([])} api={{ edit: vi.fn() }} onClose={() => {}} />); });
  const dialog = document.querySelector<HTMLElement>('[data-board-task-dialog]')!;
  const field = dialog.querySelector('input')!;
  field.focus();
  resize(161, 52);
  expect(dialog.style.top).toContain('132.5px');
  expect(dialog.style.maxHeight).toContain('161px');
  expect(document.activeElement).toBe(field);
  resize(390, 0);
  expect(dialog.style.top).toBe('');
  expect(dialog.style.maxHeight).toBe('');
});

it.each(['en', 'tr'] as const)('shows saved flow sentences, safe step captions and ordinary notes in %s', async lang => {
  setLanguage(lang);
  const K = agora.v1.TaskHistoryKind;
  const step = 'check.' + 'x'.repeat(58);
  const flow = (word: string, count = 0, stepId = step) => ({
    kind: K.TASK_HISTORY_KIND_FLOW_STEP, actorAgentId: 'flow:release', actorUserId: 'owner', text: `${stepId} · ${word} · went back ${count}`,
  });
  const blocked = flow('blocked', 2);
  const read = async () => ({ detail: '', history: [
    flow('given', 2), flow('taken'), flow('future_word'), { ...flow('passed'), text: '<img src=x>' },
    { ...flow('reopened'), kind: K.TASK_HISTORY_KIND_REOPENED },
    { ...flow('reopened'), kind: K.TASK_HISTORY_KIND_REOPENED, actorAgentId: 'node/agent-1' },
    { ...flow('reopened'), kind: K.TASK_HISTORY_KIND_REOPENED, text: '<b>My note</b>' },
    blocked, { ...blocked }, { ...blocked, actorAgentId: 'flow:other' },
  ] });
  render(board([task('flow')]), { read });
  await click(t('board-task-details-for', { title: 'Task flow' }));
  const dialog = document.querySelector('[data-board-task-dialog]')!;
  const section = [...dialog.querySelectorAll('section')].find(el => el.querySelector('h3')?.textContent === t('board-task-history'))!;
  const rows = [...section.querySelectorAll('ol > li')];
  expect(rows).toHaveLength(9);
  const rowAt = (index: number) => {
    const entry = rows[index];
    if (!entry) throw new Error(`Missing history row ${index}`);
    return entry;
  };
  expect(rowAt(0).querySelector('strong')?.textContent).toContain(t('flow-word-given'));
  expect(rowAt(0).querySelector('strong')?.textContent).toContain(t('flow-word-went-back', { n: 2 }));
  expect(rowAt(0).querySelector('[data-flow-history-step]')?.textContent).toContain(t('flow-word-given'));
  expect(rowAt(0).textContent).not.toContain(step);
  expect(rowAt(0).querySelector('[data-flow-history-step]')?.getAttribute('title')).toBe(step);
  expect(rowAt(0).querySelector('.truncate')).toBeNull();
  expect(rowAt(0).textContent).not.toContain('flow:release');
  expect(rowAt(1).querySelector('[data-flow-history-step]')).toBeNull();
  expect(rowAt(1).textContent).not.toContain(step);
  expect(rowAt(1).textContent).not.toContain(t('flow-word-went-back', { n: 0 }));
  for (const index of [2, 3]) {
    expect(rowAt(index).querySelector('strong')?.textContent).toBe(t('flow-word-unknown'));
    expect(rowAt(index).querySelector('[data-flow-history-step]')).toBeNull();
  }
  expect(rowAt(4).textContent).toContain(t('flow-word-reopened'));
  expect(rowAt(5).textContent).toContain(`${step} · reopened · went back 0`);
  expect(rowAt(6).textContent).toContain('<b>My note</b>');
  expect(section.querySelector('img')).toBeNull();
  expect(section.textContent).not.toContain('future_word');
  expect(section.textContent).not.toContain('<img');
  expect(rowAt(7).textContent).toContain(t('flow-word-blocked'));
  expect(rowAt(8).textContent).toContain(t('flow-word-blocked'));
});

it.each(['en', 'tr'] as const)('shows a flow give once, preserving the recipient and other people in %s', async lang => {
  setLanguage(lang);
  const K = agora.v1.TaskHistoryKind;
  const dispatch = { kind: K.TASK_HISTORY_KIND_DISPATCHED, actorUserId: 'owner', assigneeAgentId: 'build/a', atMs: 200 };
  const flow = { kind: K.TASK_HISTORY_KIND_FLOW_STEP, actorAgentId: 'flow:release', actorUserId: 'owner', text: 'assign · given · went back 0', atMs: 200 };
  const read = async () => ({ detail: '', history: [
    dispatch, flow,
    { ...dispatch, atMs: 201 }, { ...flow, atMs: 202 },
    { ...dispatch, actorUserId: 'Ada' }, flow,
    { ...dispatch, text: 'leader:g/lead' }, flow,
  ] });
  render(board([task('flow')]), { read });
  await click(t('board-task-details-for', { title: 'Task flow' }));
  const rows = document.querySelectorAll('[data-board-task-dialog] section ol > li');
  expect(rows).toHaveLength(7);
  expect(rows[0]?.textContent).toContain('release');
  expect(rows[0]?.textContent).not.toContain('assign');
  expect(rows[0]?.textContent).toContain(t('flow-word-given'));
  expect(rows[0]?.textContent).toContain('build/a');
  expect(rows[1]?.textContent).toContain(lang === 'tr' ? 'Sahip' : 'Owner');
  expect(rows[3]?.textContent).toContain('Ada');
  expect(rows[5]?.textContent).toContain('g/lead');
});
