// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { TypingGrantChip, typingGrantChipFor } from './TypingGrantChip';
import { GrantReads, grantsChanged, type ListedGrant } from './typingGrant';
import { TypingGrantsContext, type TypingGrants } from './typingOk';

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

function show(grants: TypingGrants, props = typingGrantChipFor({ id: 'n1/a-1', machineId: 'n1', projectId: 'p-9', project: 'shop-api', machine: 'laptop' })!) {
  act(() => root.render(<TypingGrantsContext.Provider value={grants}><TypingGrantChip {...props} /></TypingGrantsContext.Provider>));
}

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
