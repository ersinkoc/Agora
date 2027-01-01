// @vitest-environment jsdom
// t-18845: a command whose answer was lost may have been done. Each place with a general "It did not go through. Try again." says that it
// does not know and where to look, sends nothing again by itself, and keeps its own sentence for a refusal that is certain.
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BoardHandoffs } from '../components/BoardHandoffs';
import { BoardNotices } from '../components/BoardNotices';
import { BoardPickup, PickupMark } from '../components/BoardPickup';
import { reviewRefusal } from '../components/BoardReviewSwitch';
import { AcknowledgeHandoffContext, BoardNoticesContext, BoardPickupContext } from '../components/boardContexts';
import { GiveOutcome } from '../components/GiveTask';
import { SessionBar } from '../components/SessionBar';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel, SessionModel } from '../model';
import { TypingGrantChip, typingGrantChipFor } from '../terminal/TypingGrantChip';
import { TypingGrantsContext } from '../terminal/typingOk';
import { maybeWords, mayBeDone } from './errorText';
import { liveFlowSource } from './flowLive';
import { giveTask } from './give';
import { hubRecordRefusal } from './hubRecord';
import { CommandError } from './live';
import { failure } from './refusal';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** The ways an answer is lost: this window's link, the machine's link, no answer in time, the hub away. */
const LOST: [string, CommandError][] = [
  ['this window\'s link', new CommandError('node.offline', {}, true)],
  ['the machine\'s link', new CommandError('node.offline', { node_id: 'n1' })],
  ['no answer in time', new CommandError('node.timeout', { node_id: 'n1' })],
  ['the hub away', new CommandError('hub.unreachable')],
];
/** Certain that nothing was done: never left this window, never left the hub, or refused. */
const CERTAIN: [string, CommandError][] = [
  ['never left this window', new CommandError('node.offline', {})],
  ['never left the hub', new CommandError('node.offline', { node_id: 'n1', relayed: 'false' })],
  ['refused', new CommandError('auth.forbidden', { action: 'X' })],
];
const LOOK = 'look at the board before you do it again';

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); });
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); });
const show = async (node: ReactNode) => { act(() => root.render(node)); await settle(); };
const alert = () => host.querySelector('[role="alert"]')?.textContent ?? '';

describe('mayBeDone', () => {
  it.each(LOST)('does not know after %s', (_, e) => {
    expect(mayBeDone(e)).toBe(true);
    expect(maybeWords(e, 'board-task-uncertain')).toContain(LOOK);
  });
  it.each(CERTAIN)('knows that nothing was done: %s', (_, e) => {
    expect(mayBeDone(e)).toBe(false);
    expect(maybeWords(e, 'board-task-uncertain')).toBeUndefined();
  });
  it('takes a failure without a code as the place\'s own', () => {
    for (const e of [undefined, null, 'x', new Error('x')]) expect(maybeWords(e, 'board-task-uncertain')).toBeUndefined();
  });
});

describe('giving a task', () => {
  const agent = { id: 'n1/a', name: 'Ada', machineId: 'n1', machine: 'laptop' } as AgentTileModel;
  const task = { projectId: 'p', taskId: 't', title: 'T' } as never;
  it.each(LOST)('says that it may have been given, sent once: %s', async (_, e) => {
    const command = vi.fn(async () => { throw e; });
    const result = await giveTask(command, agent, task);
    expect(result).toEqual({ ok: false, key: 'give-uncertain' });
    expect(command).toHaveBeenCalledTimes(1);
    // The board and the agent say first whether it has the task: no second agent is offered here.
    await show(<GiveOutcome result={result} agent={agent} onClose={() => {}} onBack={() => {}} />);
    expect(alert()).toContain('may have been given');
    expect(host.textContent).not.toContain(t('give-other-agent'));
  });
  it('keeps the offline sentence, and the choice of another agent, where the hub never sent it', async () => {
    const result = await giveTask(async () => { throw new CommandError('node.offline', { node_id: 'n1', relayed: 'false' }); }, agent, task);
    expect(result).toEqual({ ok: false, key: 'give-refused-offline' });
    await show(<GiveOutcome result={result} agent={agent} onClose={() => {}} onBack={() => {}} />);
    expect(host.textContent).toContain(t('give-other-agent'));
  });
});

describe('a flow', () => {
  const source = (e: unknown) => liveFlowSource({ boards: [{ projectId: 'p', folders: [], tasks: [] }], hubCapabilities: ['flow.v1'], machines: [], agents: [], owner: true, version: 0,
    send: async () => { throw e; }, sign: async () => ({}) });
  const request = { text: 'x', name: 'n', limits: { tasks: 1, stepsPerTask: 1, checksPerHour: 1 }, hours: 1, includeSkipPermissions: false, bindings: [] };
  it.each(LOST)('says that the change may have been made: %s', async (_, e) => {
    await expect(source(e).stop!('p', 'ab'.repeat(32))).rejects.toBe('flow-stop-answer-lost');
    await expect(source(e).enable!('p', request as never)).rejects.toBe('flow-setup-answer-lost');
  });
  it('keeps the sentence of a certain refusal', async () => {
    await expect(source(CERTAIN[1]![1]).stop!('p', 'ab'.repeat(32))).rejects.toBe('team-refused-offline');
    await expect(source(CERTAIN[2]![1]).enable!('p', request as never)).rejects.toBe('flow-refused-forbidden');
  });
});

describe('a board\'s settings', () => {
  it.each(LOST)('the Review switch does not know: %s', (_, e) => { expect(reviewRefusal(e)).toContain(LOOK); });
  it('the Review switch keeps a certain refusal', () => { expect(reviewRefusal(new Error('x'))).toBe(t('board-review-failed')); });

  const notices = (e: unknown) => {
    const first = { channel: '', dispatcher: false, active: true, inactiveReason: '' };
    const read = vi.fn(async () => (save.mock.calls.length ? { ...first, dispatcher: true } : first));
    const save = vi.fn(async () => { throw e; });
    return { read, save, channels: () => ['#ops'] };
  };
  it.each(LOST)('the notices do not know, and show what is kept now: %s', async (_, e) => {
    const api = notices(e);
    await show(<BoardNoticesContext.Provider value={api as never}><BoardNotices projectId="p" /></BoardNoticesContext.Provider>);
    act(() => host.querySelector<HTMLInputElement>('[data-board-notices-dispatcher]')!.click());
    await settle();
    expect(alert()).toContain(LOOK);
    expect(api.save).toHaveBeenCalledTimes(1);
    expect(api.read).toHaveBeenCalledTimes(2);
    expect(host.querySelector<HTMLInputElement>('[data-board-notices-dispatcher]')!.checked).toBe(true);
  });
  it('the notices keep a certain refusal and read nothing again', async () => {
    const api = notices(CERTAIN[2]![1]);
    await show(<BoardNoticesContext.Provider value={api as never}><BoardNotices projectId="p" /></BoardNoticesContext.Provider>);
    act(() => host.querySelector<HTMLInputElement>('[data-board-notices-dispatcher]')!.click());
    await settle();
    expect(alert()).toBe(t('board-notices-failed'));
    expect(api.read).toHaveBeenCalledTimes(1);
  });

  const pickup = (e: unknown) => {
    const first = { enabled: true, nodeIds: [] as string[], agentKinds: [], active: true, inactiveReason: '' };
    const save = vi.fn(async () => { throw e; });
    const mark = vi.fn(async () => { throw e; });
    return { save, mark, read: vi.fn(async () => (save.mock.calls.length ? { ...first, nodeIds: ['n1'] } : first)), machines: () => [{ id: 'n1', name: 'laptop' }], kinds: () => [] };
  };
  it.each(LOST)('the pickup rule does not know, and shows what is kept now: %s', async (_, e) => {
    const api = pickup(e);
    await show(<BoardPickupContext.Provider value={api as never}><BoardPickup projectId="p" /></BoardPickupContext.Provider>);
    const box = () => host.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    act(() => box().click());
    await settle();
    expect(alert()).toContain(LOOK);
    expect(api.save).toHaveBeenCalledTimes(1);
    expect(box().checked).toBe(true);
  });
  it.each(LOST)('a task\'s mark does not know: %s', async (_, e) => {
    const api = pickup(e);
    await show(<BoardPickupContext.Provider value={api as never}><PickupMark projectId="p" taskId="t" marked={false} /></BoardPickupContext.Provider>);
    act(() => host.querySelector('button')!.click());
    await settle();
    expect(alert()).toContain(LOOK);
    expect(api.mark).toHaveBeenCalledTimes(1);
  });
  it('the pickup rule and mark keep a certain refusal', async () => {
    const api = pickup(CERTAIN[2]![1]);
    await show(<BoardPickupContext.Provider value={api as never}><PickupMark projectId="p" taskId="t" marked={false} /></BoardPickupContext.Provider>);
    act(() => host.querySelector('button')!.click());
    await settle();
    expect(alert()).toBe(t('board-pickup-failed'));
  });
});

describe('a handoff', () => {
  const press = async (e: unknown) => {
    const acknowledge = vi.fn(async () => { throw e; });
    await show(<AcknowledgeHandoffContext.Provider value={acknowledge}>
      <BoardHandoffs deliveries={[{ id: 'd', receiver: 'Ada', state: 'unresolved', acknowledged: false } as never]} /></AcknowledgeHandoffContext.Provider>);
    act(() => host.querySelector('button')!.click());
    await settle();
    expect(acknowledge).toHaveBeenCalledTimes(1);
  };
  it.each(LOST)('does not know whether it was acknowledged: %s', async (_, e) => { await press(e); expect(alert()).toContain(LOOK); });
  it('keeps a certain refusal', async () => { await press(CERTAIN[2]![1]); expect(alert()).toBe(t('board-handoff-acknowledge-failed')); });
});

describe('an agent\'s own settings', () => {
  const session: SessionModel = { modes: [{ id: 'build', name: 'Build', description: '', skipsPermissions: false }, { id: 'plan', name: 'Plan', description: '', skipsPermissions: false }],
    currentMode: 'build', models: [], currentModel: '', contextTokens: 0, contextWindow: 0 };
  const pick = async (e: unknown) => {
    const choose = vi.fn(async () => failure('n1', e));
    await show(<SessionBar part="controls" agentKey="n1/a" session={session} choose={choose} />);
    await act(async () => { host.querySelector<HTMLButtonElement>('button')!.click(); });
    const plan = [...document.body.querySelectorAll<HTMLButtonElement>('[role^="menuitem"], button')].find((b) => b.textContent?.includes('Plan'))!;
    await act(async () => { plan.click(); });
    await settle();
    expect(choose).toHaveBeenCalledTimes(1);
  };
  it.each(LOST)('may have switched: %s', async (_, e) => { await pick(e); expect(host.textContent).toContain(t('session-change-uncertain')); });
  it.each(CERTAIN)('did not switch: %s', async (_, e) => { await pick(e); expect(host.textContent).toContain(t('session-change-failed')); });
});

describe('ending a permission to type', () => {
  const press = async (e: unknown, ended: boolean) => {
    let list = [{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: Date.now() + 30 * 60_000 }];
    const end = vi.fn(async () => { if (ended) list = []; throw e; });
    const props = typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', projectId: 'p', project: 'shop', machine: 'laptop' })!;
    await show(<TypingGrantsContext.Provider value={{ list: async () => list, end }}><TypingGrantChip {...props} /></TypingGrantsContext.Provider>);
    act(() => host.querySelector<HTMLButtonElement>('[data-typing-grant] button')!.click());
    await settle();
    expect(end).toHaveBeenCalledTimes(1);
  };
  it.each(LOST)('reads the list again, and the permission goes if it ended: %s', async (_, e) => { await press(e, true); expect(host.querySelector('[data-typing-grant]')).toBeNull(); });
  it.each(LOST)('says that it may have ended while it is still listed: %s', async (_, e) => { await press(e, false); expect(alert()).toBe(t('typing-grant-end-uncertain')); });
  it('keeps a certain refusal', async () => { await press(CERTAIN[2]![1], false); expect(alert()).toBe(t('typing-grant-end-failed')); });
});

describe('confirming your Agora\'s address', () => {
  it.each(LOST)('may have been confirmed: %s', (_, e) => { expect(hubRecordRefusal(e)).toBe('hub-record-uncertain'); });
  it('keeps the other refusals', () => {
    expect(hubRecordRefusal(new CommandError('hub.record_stale'))).toBe('hub-record-failed-changed');
    expect(hubRecordRefusal(CERTAIN[2]![1])).toBe('hub-record-failed');
  });
});
