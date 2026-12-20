// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { GrantAsk } from '../net/grant';
import { TypingGrantChip, TypingGrantsStatus, typingGrantChipFor, useGrantRereads } from './TypingGrantChip';
import { GrantReads, grantsChanged, onGrantsChanged, type ListedGrant } from './typingGrant';
import { signRecorded } from './signedHere';
import { TypingGrantsContext, TypingOkContext, type GiveTypingOk, type TypingGrants } from './typingOk';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
const NOW = Date.UTC(2026, 11, 7, 10, 0, 0);
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] });
  vi.setSystemTime(NOW);
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const flush = async () => { await act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); }); };
const chip = () => host.querySelector('[data-typing-grant]');

function machine(list: ListedGrant[]) {
  const reads = new GrantReads(async () => list);
  const end = vi.fn(async (_m: string, id: string) => { list.splice(list.findIndex((g) => g.grantId === id), 1); });
  return { list, reads, end };
}

function show(grants: TypingGrants, props = typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', projectId: 'p-9', project: 'shop-api', machine: 'laptop' })!,
  give?: GiveTypingOk) {
  act(() => root.render(
    <TypingOkContext.Provider value={give}><TypingGrantsContext.Provider value={grants}><TypingGrantChip {...props} /></TypingGrantsContext.Provider></TypingOkContext.Provider>,
  ));
}
const button = (name: string) => [...(chip()?.querySelectorAll('button') ?? [])].find((b) => b.textContent === name);

describe('the typing grant chip (t-3728)', () => {
  it('shows the minutes left of this agent\'s grant, counts them down, and goes when it ends', async () => {
    const m = machine([{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 52 * 60_000 }]);
    show({ list: (x) => m.reads.list(x), end: m.end });
    await flush();
    expect(chip()?.textContent).toContain('You can type · 52 min');
    await act(async () => { vi.advanceTimersByTime(60_000 + 10); });
    expect(chip()?.textContent).toContain('51 min');
    for (let i = 0; i < 50; i++) await act(async () => { vi.advanceTimersByTime(60_000); });
    expect(chip()?.textContent).toContain('1 min');
    await act(async () => { vi.advanceTimersByTime(60_000); });
    expect(chip()).toBeNull();
    m.reads.close();
  });

  it('says when the grant reaches the whole project or machine, since End ends it there too', async () => {
    const m = machine([{ grantId: 'g2', scope: 'project:p-9', commands: ['terminal.input'], expiresAtMs: NOW + 10 * 60_000 }]);
    show({ list: (x) => m.reads.list(x), end: m.end });
    await flush();
    expect(chip()?.textContent).toContain('You can type · 10 min · all of shop-api');
    m.list[0] = { grantId: 'g3', scope: 'node', commands: ['terminal.*'], expiresAtMs: NOW + 20 * 60_000 };
    act(() => grantsChanged('n1'));
    await flush();
    expect(chip()?.textContent).toContain('You can type · 20 min · all on laptop');
    m.list[0] = { grantId: 'g4', scope: 'node', commands: ['terminal.*'], expiresAtMs: NOW + 475 * 60_000 };
    act(() => grantsChanged('n1'));
    await flush();
    expect(chip()?.textContent).toContain('You can type · 7 h 55 min · all on laptop');
    m.reads.close();
  });

  it('End revokes the grant on its machine and the chip reads the list again', async () => {
    const m = machine([{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 30 * 60_000 }]);
    show({ list: (x) => m.reads.list(x), end: m.end });
    await flush();
    const end = chip()!.querySelector('button')!;
    expect(end.getAttribute('aria-label')).toBe('End: You can type · 30 min');
    await act(async () => { end.click(); });
    await flush();
    expect(m.end).toHaveBeenCalledWith('n1', 'g1');
    expect(chip()).toBeNull();
    m.reads.close();
  });

  it('a failed End says so and keeps the chip; a viewer gets no End', async () => {
    const m = machine([{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 30 * 60_000 }]);
    show({ list: (x) => m.reads.list(x), end: async () => { throw new Error('offline'); } });
    await flush();
    await act(async () => { chip()!.querySelector('button')!.click(); });
    await flush();
    expect(chip()?.querySelector('[role="alert"]')?.textContent).toBe('It did not end. Try again.');
    show({ list: (x) => m.reads.list(x) });
    await flush();
    expect(chip()?.querySelector('button')).toBeNull();
    m.reads.close();
  });

  it('shows nothing for another agent\'s grant, a closed agent or one with no terminal', async () => {
    const m = machine([{ grantId: 'g1', scope: 'agent:a-2', commands: ['terminal.input'], expiresAtMs: NOW + 30 * 60_000 }]);
    show({ list: (x) => m.reads.list(x), end: m.end });
    await flush();
    expect(chip()).toBeNull();
    expect(typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', closed: true })).toBeUndefined();
    expect(typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', terminal: false })).toBeUndefined();
    m.reads.close();
  });
});

describe('a pane shows only its agent\'s own grant; the status bar each wider grant once (t-4403)', () => {
  it('a pane\'s chip (agentOnly) leaves a project\'s or machine\'s grant out, and shows the agent\'s own beside one', async () => {
    const m = machine([{ grantId: 'g2', scope: 'project:p-9', commands: ['terminal.input'], expiresAtMs: NOW + 50 * 60_000 },
      { grantId: 'g3', scope: 'node', commands: ['terminal.input'], expiresAtMs: NOW + 90 * 60_000 }]);
    const props = { ...typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', projectId: 'p-9', project: 'shop-api', machine: 'laptop' })!, agentOnly: true };
    show({ list: (x) => m.reads.list(x), end: m.end }, props);
    await flush();
    expect(chip()).toBeNull();
    m.list.push({ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 20 * 60_000 });
    act(() => grantsChanged('n1'));
    await flush();
    expect(chip()?.textContent).toContain('You can type · 20 min');
    expect(chip()?.textContent).not.toContain('all ');
    m.reads.close();
  });

  const chips = () => [...host.querySelectorAll('[data-typing-grant]')].map((c) => c.querySelector('.truncate')?.textContent);
  const status = (grants: TypingGrants) => act(() => root.render(<TypingGrantsContext.Provider value={grants}>
    <TypingGrantsStatus machines={[{ id: 'n1', name: 'laptop', online: true }, { id: 'n2', name: 'server', online: true }, { id: 'n3', name: 'old', online: false }]}
      projects={[{ projectId: 'github.com/acme/Shop-API#main', project: 'shop-api' }, { projectId: 'p-9', project: 'shop-api' }]} />
  </TypingGrantsContext.Provider>));

  it('the status bar shows each grant for a whole project or machine once, on each online machine, and never one agent\'s', async () => {
    const lists: Record<string, ListedGrant[]> = {
      n1: [{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 30 * 60_000 },
        { grantId: 'g2', scope: 'project:github.com/acme/shop-api#main', commands: ['terminal.input'], expiresAtMs: NOW + 157 * 60_000 }],
      n2: [{ grantId: 'g3', scope: 'node', commands: ['terminal.input', 'agent.prompt'], expiresAtMs: NOW + 45 * 60_000 },
        { grantId: 'g4', scope: 'project:p-unknown', commands: ['terminal.input'], expiresAtMs: NOW + 10 * 60_000 },
        { grantId: 'g5', scope: 'node', commands: ['agent.stop'], expiresAtMs: NOW + 10 * 60_000 },
        { grantId: 'g6', scope: 'node', commands: ['terminal.input'], expiresAtMs: 0 }],
      n3: [{ grantId: 'g7', scope: 'node', commands: ['terminal.input'], expiresAtMs: NOW + 10 * 60_000 }],
    };
    const asked: string[] = [];
    const end = vi.fn(async (node: string, id: string) => { lists[node]!.splice(lists[node]!.findIndex((g) => g.grantId === id), 1); });
    status({ list: async (node) => { asked.push(node); return lists[node] ?? []; }, end });
    await flush();
    expect(chips()).toEqual(['You can type · 2 h 37 min · all of shop-api', 'You can type · 45 min · all on server', 'You can type · 10 min · all of p-unknown']);
    expect(asked).not.toContain('n3');
    // End there ends it on its machine, and the line goes.
    await act(async () => { host.querySelector<HTMLButtonElement>('[data-grant-reach="machine"] button')!.click(); });
    await flush();
    expect(end).toHaveBeenCalledWith('n2', 'g3');
    expect(chips()).toEqual(['You can type · 2 h 37 min · all of shop-api', 'You can type · 10 min · all of p-unknown']);
  });

  it('a window without the grants (a viewer\'s) shows none', () => {
    act(() => root.render(<TypingGrantsStatus machines={[{ id: 'n1', name: 'laptop', online: true }]} projects={[]} />));
    expect(host.querySelector('[data-typing-grant]')).toBeNull();
  });
});

describe('Extend, offered in a grant\'s last minutes (t-3816, ADR-0041 Amendment B, C: ask ahead, not on refusal)', () => {
  afterEach(() => { localStorage.removeItem('agora.typingOk.v1'); localStorage.removeItem('agora.typing.signed.v1'); });
  /** The owner's own devices, as the hub lists them (t-3777). */
  const MINE: ReadonlySet<string> = new Set(['phone', 'laptop-1']);
  /** Writes `g` down as signed by this device on n1, as the window does when it signs (t-5452, App's `signRecorded`). */
  const signedHere = (g: ListedGrant) => signRecorded('n1', async () => ({ grantId: g.grantId ?? '', scope: g.scope ?? '', commands: [...(g.commands ?? [])],
    expiresAtMs: Number(g.expiresAtMs), signerDeviceId: g.signerDeviceId ?? '' }));

  /** The owner's machine: Extend signs a new grant, which the machine then lists (with the id it was given). The grants listed at the
   *  start under one of the person's devices are this device's (`signed`, as signed here), and so is each one Extend signs. */
  async function owner(list: ListedGrant[], signed = true) {
    const m = machine(list);
    if (signed) for (const g of list) if (MINE.has(g.signerDeviceId ?? '')) await signedHere(g);
    const asked: GrantAsk[] = [];
    const give = vi.fn(async (_node: string, ask: GrantAsk) => {
      asked.push(ask);
      const g = { grantId: `g${list.length + 10}`, scope: ask.scope, commands: ask.commands, expiresAtMs: Date.now() + (ask.ttlMs ?? 0), signerDeviceId: 'phone' };
      await signedHere(g);
      list.push(g);
    });
    return { ...m, asked, give };
  }

  it('never re-signs a grant the hub lists under one of the person\'s devices that this device did not sign itself, exactly so (t-5452)', async () => {
    // agora-ac's N1: a compromised hub could list a typing grant of a whole machine under the person's device id; one press would sign it.
    const forged = { grantId: 'gx', scope: 'node', commands: ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach'], expiresAtMs: NOW + 3 * 60_000, signerDeviceId: 'phone' };
    const o = await owner([forged], false);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    await flush();
    expect(chip()?.textContent).toContain('3 min');
    expect(button('Extend 1 h')).toBeUndefined();
    expect(button('End')).toBeDefined();
    // This device's own grant of another reach, or with another end, does not make it so.
    await signedHere({ ...forged, scope: 'agent:a-1' });
    await signedHere({ ...forged, expiresAtMs: NOW + 4 * 60_000 });
    act(() => grantsChanged('n1'));
    await flush();
    expect(button('Extend 1 h')).toBeUndefined();
    // Once this device signed that very grant (typing alone, listed with the class spelled out), Extend is offered for it.
    await signedHere({ ...forged, commands: ['terminal.input'] });
    act(() => grantsChanged('n1'));
    await flush();
    expect(button('Extend 1 h')).toBeDefined();
    expect(o.give).not.toHaveBeenCalled();
    // agent-205's F1: Extend signs what this device signed (typing alone), not the listed spelling, whose `agent.prompt` would by name
    // also reach chat agents on the whole machine.
    await act(async () => { button('Extend 1 h')!.click(); });
    await flush();
    expect(o.asked).toEqual([{ scope: 'node', commands: ['terminal.input'], kind: 'typing', ttlMs: 60 * 60_000 }]);
    o.reads.close();
  });

  it('shows from 5 minutes before the end, signs the same reach and commands for the last chosen length, and ends the old grant', async () => {
    localStorage.setItem('agora.typingOk.v1', JSON.stringify({ minutes: 240, scope: 'project', messages: true }));
    const o = await owner([{ grantId: 'g1', scope: 'project:p-9', commands: ['terminal.input', 'agent.prompt'], expiresAtMs: NOW + 6 * 60_000, signerDeviceId: 'phone' }]);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    await flush();
    expect(chip()?.textContent).toContain('6 min');
    expect(button('Extend 4 h')).toBeUndefined();
    expect(chip()?.classList.contains('typing-grant--ending')).toBe(false);
    await act(async () => { vi.advanceTimersByTime(60_000 + 10); });
    expect(chip()?.classList.contains('typing-grant--ending')).toBe(true);
    const extend = button('Extend 4 h')!;
    expect(extend.getAttribute('aria-label')).toBe('Allow it for 4 hours from now: You can type · 5 min · all of shop-api');
    await act(async () => { extend.click(); });
    await flush();
    expect(o.asked).toEqual([{ scope: 'project:p-9', commands: ['terminal.input', 'agent.prompt'], kind: 'typing', ttlMs: 240 * 60_000 }]);
    expect(o.end).toHaveBeenCalledWith('n1', 'g1');
    expect(chip()?.textContent).toContain('You can type · 4 h 0 min · all of shop-api');
    expect(button('Extend 4 h')).toBeUndefined();
    // End after Extend leaves nothing that types there: the old grant is gone, the new one ends.
    await act(async () => { button('End')!.click(); });
    await flush();
    expect(o.list).toEqual([]);
    expect(chip()).toBeNull();
    o.reads.close();
  });

  it('two presses in one tick sign once (agora-ac\'s n1): no second grant that End would leave running', async () => {
    const o = await owner([{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 4 * 60_000, signerDeviceId: 'phone' }]);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    await flush();
    const extend = button('Extend 1 h')!;
    await act(async () => { extend.click(); extend.click(); });
    await flush();
    expect(o.give).toHaveBeenCalledTimes(1);
    expect(o.list.map((g) => g.grantId)).toEqual(['g11']);
    await act(async () => { button('End')!.click(); button('End')!.click(); });
    await flush();
    expect(o.end).toHaveBeenCalledTimes(2);
    expect(o.list).toEqual([]);
    o.reads.close();
  });

  it('is not offered to a window that cannot sign, nor for a grant wider than typing', async () => {
    const o = await owner([{ grantId: 'g1', scope: 'node', commands: ['terminal.*'], expiresAtMs: NOW + 3 * 60_000, signerDeviceId: 'phone' }]);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    await flush();
    expect(chip()?.textContent).toContain('3 min');
    expect(button('Extend 1 h')).toBeUndefined();
    o.list[0] = { grantId: 'g2', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 3 * 60_000, signerDeviceId: 'phone' };
    await signedHere(o.list[0]);
    act(() => grantsChanged('n1'));
    await flush();
    expect(button('Extend 1 h')).toBeDefined();
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, undefined);
    await flush();
    expect(button('Extend 1 h')).toBeUndefined();
    o.reads.close();
  });

  it('a failed Extend says so and keeps the old grant; the press keeps the keyboard where it is', async () => {
    const o = await owner([{ grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 2 * 60_000, signerDeviceId: 'phone' }]);
    const give = vi.fn(async () => { throw Object.assign(new Error('bad'), { code: 'approval.signature_invalid' }); });
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, give);
    await flush();
    const extend = button('Extend 1 h')!;
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    extend.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    await act(async () => { extend.click(); });
    await flush();
    expect(chip()?.querySelector('[role="alert"]')?.textContent).toBeTruthy();
    expect(o.end).not.toHaveBeenCalled();
    expect(o.list.map((g) => g.grantId)).toEqual(['g1']);
    o.reads.close();
  });

  it('never re-signs a grant a member signed: it shows End and runs out, and the owner\'s own grant comes first (t-3777)', async () => {
    // The owner's window lists the grants members signed too. Extending one would make it the owner's and its member could not end it.
    const o = await owner([{ grantId: 'gm', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 3 * 60_000, signerDeviceId: 'eda-laptop' }]);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    await flush();
    expect(chip()?.textContent).toContain('3 min');
    expect(button('Extend 1 h')).toBeUndefined();
    expect(button('End')).toBeDefined();
    // Without the person's devices known, nothing is extended either.
    show({ list: (x) => o.reads.list(x), end: o.end }, undefined, o.give);
    await flush();
    expect(button('Extend 1 h')).toBeUndefined();
    // A grant of the owner's own, even one ending sooner, is the one the chip shows and extends.
    const go = { grantId: 'go', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 2 * 60_000, signerDeviceId: 'laptop-1' };
    await signedHere(go);
    o.list.push(go);
    show({ list: (x) => o.reads.list(x), end: o.end, mine: MINE }, undefined, o.give);
    act(() => grantsChanged('n1'));
    await flush();
    expect(chip()?.textContent).toContain('2 min');
    await act(async () => { button('Extend 1 h')!.click(); });
    await flush();
    expect(o.end).toHaveBeenCalledWith('n1', 'go');
    expect(o.end).not.toHaveBeenCalledWith('n1', 'gm');
    expect(o.list.map((g) => g.grantId)).toEqual(['gm', 'g12']);
    o.reads.close();
  });
});

describe('reading again after the link or a machine comes back (t-3816)', () => {
  it('a read that answers after a newer one does not count', async () => {
    let resolveSlow: (g: ListedGrant[]) => void = () => {};
    let n = 0;
    const list = vi.fn((): Promise<readonly ListedGrant[]> => (++n === 1
      ? new Promise<ListedGrant[]>((r) => { resolveSlow = r; })
      : Promise.resolve([])));
    show({ list });
    await flush();
    act(() => grantsChanged('n1'));
    await flush();
    resolveSlow([{ grantId: 'old', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 30 * 60_000 }]);
    await flush();
    expect(chip()).toBeNull();
  });

  function Rereads({ link, online }: { link: string; online: string }) { useGrantRereads(link, online); return null; }

  it('reads every machine again when the link is live again, and a machine when it is back online; not at the first link or view', () => {
    const heard: string[] = [];
    const offs = ['n1', 'n2', 'n3'].map((m) => onGrantsChanged(m, () => heard.push(m)));
    const at = (link: string, online: string) => act(() => root.render(<Rereads link={link} online={online} />));
    at('connecting', '');
    at('live', '');
    at('live', 'n1\nn2');
    expect(heard).toEqual([]);
    at('offline', 'n1\nn2');
    at('live', 'n1\nn2');
    expect(heard).toEqual(['n1', 'n2', 'n3']);
    heard.length = 0;
    at('live', 'n1');
    at('live', 'n1\nn2');
    expect(heard).toEqual(['n2']);
    for (const off of offs) off();
  });
});
