// @vitest-environment jsdom
// ADR-0131 in the window: the hub's marks and pickups on the board (the hub's word only, kept through a task's moves and the snapshot),
// the owner's settings on the board card (saved machines and kinds always offered, why it is paused), and the mark on an open card.
import { type BoardPickupApi, BoardPickupContext } from '../components/boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BoardPickup, PickupMark } from '../components/BoardPickup';
import { savePickup, type PickupSettings } from './pickup';
import { applyEvent, boards, emptyView, fromSnapshot } from './view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); });

const hub = (seq: number, body: Record<string, unknown>) => ({ producerId: 'hub', seq, ...body }) as never;
const task = (seq: number, owner = '') => hub(seq, { body: 'taskChanged', taskChanged: { taskId: 't1', projectId: 'p', title: 'Do it', claimedByAgentId: owner, done: false } });
const card = (v: ReturnType<typeof emptyView>) => boards(v).find((b) => b.projectId === 'p')?.tasks.find((t) => t.taskId === 't1');

describe('marks and pickups on the board', () => {
  it('come from the hub only and stay through the task\'s moves', () => {
    const v = emptyView();
    applyEvent(v, 1, task(1));
    applyEvent(v, 2, { producerId: 'n1', seq: 1, body: 'taskPickupEligible', taskPickupEligible: { projectId: 'p', taskId: 't1', eligible: true } } as never);
    expect(card(v)?.pickup).toBeUndefined();
    applyEvent(v, 3, hub(2, { body: 'taskPickupEligible', taskPickupEligible: { projectId: 'p', taskId: 't1', eligible: true } }));
    expect(card(v)?.pickup).toBe(true);
    applyEvent(v, 4, task(3, 'n2/a'));
    applyEvent(v, 5, hub(4, { body: 'taskPickedUp', taskPickedUp: { projectId: 'p', taskId: 't1', nodeId: 'n2', agentId: 'n2/a', runId: new Uint8Array(16), atMs: 9, rule: 'take_next' } }));
    expect(card(v)).toMatchObject({ pickup: true, pickedUp: { atMs: 9 }, status: 'claimed' });
    // Released, then claimed by hand by another agent: not the rule's claim, so no pickup is said.
    applyEvent(v, 6, task(5, ''));
    expect(card(v)?.pickedUp).toBeUndefined();
    applyEvent(v, 61, task(51, 'n1/b'));
    expect(card(v)?.pickedUp).toBeUndefined();
    // The rule's claim finished: said on the done card too.
    applyEvent(v, 62, task(52, 'n2/a'));
    applyEvent(v, 63, hub(53, { body: 'taskChanged', taskChanged: { taskId: 't1', projectId: 'p', title: 'Do it', claimedByAgentId: 'n2/a', done: true } }));
    expect(card(v)).toMatchObject({ status: 'done', pickedUp: { atMs: 9 } });
    applyEvent(v, 70, hub(60, { body: 'taskPickupEligible', taskPickupEligible: { projectId: 'p', taskId: 't1', eligible: false } }));
    expect(card(v)?.pickup).toBeUndefined();
    const s = fromSnapshot({ pos: 1, tasks: [{ taskId: 't1', projectId: 'p', title: 'x', claimedByAgentId: 'n2/a', pickupEligible: true, pickedUp: { agentId: 'n2/a', atMs: 3 } }] } as never);
    expect(card(s)).toMatchObject({ pickup: true, pickedUp: { atMs: 3 } });
  });
});

describe('the owner\'s pickup settings', () => {
  it('save only what the hub takes and read it back', async () => {
    const sent: unknown[] = [];
    const command = async (_n: string, body: Record<string, unknown>) => {
      sent.push(body);
      return body.taskPickupSettingsGet ? { taskPickupSettings: { enabled: true, nodeIds: ['n1'], agentKinds: [], active: true } } : {};
    };
    const got = await savePickup(command as never, 'p', { enabled: true, nodeIds: ['n1', 'n1', 'a b'], agentKinds: ['k'.repeat(65)] });
    expect(sent[0]).toEqual({ taskPickupSettingsSet: { projectId: 'p', enabled: true, nodeIds: ['n1'], agentKinds: [] } });
    expect(got).toEqual({ enabled: true, nodeIds: ['n1'], agentKinds: [], active: true, inactiveReason: '' });
  });

  it('offer the project\'s machines and kinds and the saved ones, say why it is paused, and save each change', async () => {
    const read: PickupSettings = { enabled: true, nodeIds: ['gone'], agentKinds: [], active: false, inactiveReason: 'not_shared' };
    const saved: unknown[] = [];
    const api: BoardPickupApi = {
      machines: () => [{ id: 'n1', name: 'laptop' }],
      kinds: () => ['codex'],
      read: async () => read,
      save: async (_p, next) => { saved.push(next); return { ...read, ...next, active: true, inactiveReason: '' }; },
    };
    act(() => root.render(<BoardPickupContext.Provider value={api}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    await settle();
    const boxes = [...host.querySelectorAll<HTMLInputElement>('input[type=checkbox]')];
    expect(boxes.map((b) => b.parentElement?.textContent)).toEqual(['laptop', 'gone', 'codex']);
    expect(boxes.map((b) => b.checked)).toEqual([false, true, false]);
    expect(host.textContent).toContain('one machine');
    await act(async () => { boxes[2]!.click(); });
    await settle();
    expect(saved).toEqual([{ enabled: true, nodeIds: ['gone'], agentKinds: ['codex'] }]);
    expect(host.textContent).not.toContain('Paused');
    await act(async () => { host.querySelector<HTMLButtonElement>('[role=switch]')!.click(); });
    await settle();
    expect(saved[1]).toMatchObject({ enabled: false });
    expect(host.querySelectorAll('input[type=checkbox]')).toHaveLength(0);
  });

  it('tells two machines of one name apart in the machine list', async () => {
    const read: PickupSettings = { enabled: true, nodeIds: [], agentKinds: [], active: true, inactiveReason: '' };
    const api: BoardPickupApi = { machines: () => [{ id: 'n1', name: 'box' }, { id: 'n2', name: 'box' }, { id: 'n3', name: 'solo' }], kinds: () => [], read: async () => read };
    act(() => root.render(<BoardPickupContext.Provider value={api}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    await settle();
    const boxes = [...host.querySelectorAll<HTMLInputElement>('input[type=checkbox]')];
    expect(boxes.map((b) => b.parentElement?.textContent)).toEqual(['box · n1', 'box · n2', 'solo']);
  });

  it('cannot be changed without a live link, and shows nothing when the hub does not answer', async () => {
    const off: PickupSettings = { enabled: false, nodeIds: [], agentKinds: [], active: false, inactiveReason: '' };
    act(() => root.render(<BoardPickupContext.Provider value={{ machines: () => [], kinds: () => [], read: async () => off }}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    await settle();
    expect(host.querySelector<HTMLButtonElement>('[role=switch]')?.disabled).toBe(true);
    act(() => root.render(<BoardPickupContext.Provider value={{ machines: () => [], kinds: () => [], read: () => Promise.reject(new Error('auth.forbidden')) }}><BoardPickup projectId="q" /></BoardPickupContext.Provider>));
    await settle();
    expect(host.querySelector('[data-board-pickup]')).toBeNull();
  });
});

describe('the mark on an open card', () => {
  it('offers and stops offering, and only says it without a live link', async () => {
    const marks: unknown[] = [];
    const api: BoardPickupApi = { machines: () => [], kinds: () => [], read: async () => ({ enabled: false, nodeIds: [], agentKinds: [], active: false, inactiveReason: '' }), mark: async (...a) => { marks.push(a); } };
    act(() => root.render(<BoardPickupContext.Provider value={api}><PickupMark projectId="p" taskId="t1" marked={false} /></BoardPickupContext.Provider>));
    await act(async () => { host.querySelector('button')!.click(); });
    expect(marks).toEqual([['p', 't1', true]]);
    act(() => root.render(<BoardPickupContext.Provider value={api}><PickupMark projectId="p" taskId="t1" marked /></BoardPickupContext.Provider>));
    expect(host.textContent).toContain('Offered to idle agents');
    await act(async () => { host.querySelector('button')!.click(); });
    expect(marks[1]).toEqual(['p', 't1', false]);
    act(() => root.render(<BoardPickupContext.Provider value={{ ...api, mark: undefined }}><PickupMark projectId="p" taskId="t1" marked /></BoardPickupContext.Provider>));
    expect(host.querySelector('button')).toBeNull();
    expect(host.textContent).toContain('Offered to idle agents');
  });

  it('resets busy and ignores stale rejections when api.mark drops and recovers while in flight', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: () => void;
    const mark = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, rej) => { rejectFirst = rej; }))
      .mockImplementationOnce(() => new Promise<void>((res) => { resolveSecond = res; }));
    const api: BoardPickupApi = {
      machines: () => [],
      kinds: () => [],
      read: async () => ({ enabled: false, nodeIds: [], agentKinds: [], active: false, inactiveReason: '' }),
      mark,
    };

    act(() => root.render(<BoardPickupContext.Provider value={api}><PickupMark projectId="p" taskId="t1" marked={false} /></BoardPickupContext.Provider>));
    await act(async () => { host.querySelector('button')!.click(); });
    expect(mark).toHaveBeenCalledTimes(1);

    act(() => root.render(<BoardPickupContext.Provider value={{ ...api, mark: undefined }}><PickupMark projectId="p" taskId="t1" marked={false} /></BoardPickupContext.Provider>));
    act(() => root.render(<BoardPickupContext.Provider value={api}><PickupMark projectId="p" taskId="t1" marked={false} /></BoardPickupContext.Provider>));
    const btnAfter = host.querySelector<HTMLButtonElement>('button')!;
    expect(btnAfter.disabled).toBe(false);

    await act(async () => { rejectFirst(new Error('offline')); });
    expect(host.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { btnAfter.click(); });
    expect(mark).toHaveBeenCalledTimes(2);
    await act(async () => { resolveSecond(); });
  });

  it('BoardPickup resets saving when api.save drops and recovers in flight (F517027)', async () => {
    const baseSettings = { enabled: false, nodeIds: [], agentKinds: [], active: true, inactiveReason: '' };
    const read = vi.fn(async () => baseSettings);
    const save = vi.fn(() => new Promise<typeof baseSettings>(() => {}));
    const api: BoardPickupApi = { machines: () => [], kinds: () => [], read, save };
    act(() => root.render(<BoardPickupContext.Provider value={api}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    await settle();

    const toggle = () => host.querySelector('[data-board-pickup] button[role="switch"]') as HTMLButtonElement;
    await act(async () => { toggle().click(); });
    expect(toggle().disabled).toBe(true);

    act(() => root.render(<BoardPickupContext.Provider value={{ ...api, save: undefined }}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    act(() => root.render(<BoardPickupContext.Provider value={api}><BoardPickup projectId="p" /></BoardPickupContext.Provider>));
    expect(toggle().disabled).toBe(false);
  });
});
