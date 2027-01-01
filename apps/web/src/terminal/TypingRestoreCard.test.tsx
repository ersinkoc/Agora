// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { GrantAsk } from '../net/grant';
import { TypingRestoreCard } from './TypingRestoreCard';
import { onGrantsGiven, type ListedGrant, type LostGrant } from './typingGrant';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
const NOW = Date.UTC(2026, 11, 7, 10, 0, 0);
const MIN = 60_000;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
  vi.setSystemTime(NOW);
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const flush = async () => { await act(async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); }); };
const card = () => host.querySelector('[data-typing-restore]');
const rows = () => [...host.querySelectorAll('[data-typing-restore-rows] li')].map((li) => li.textContent);
const button = (name: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === name);

const agent: LostGrant = { scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 42 * MIN, reach: 'agent', signer: 'web-me' };
const project: LostGrant = { scope: 'project:p-9', commands: ['terminal.input', 'agent.prompt'], expiresAtMs: NOW + 125 * MIN, reach: 'project', signer: 'web-me' };
const machine: LostGrant = { scope: 'node', commands: ['terminal.input'], expiresAtMs: NOW + 3 * MIN, reach: 'machine', signer: 'web-me' };

function open(lost: LostGrant[], opts: { listed?: ListedGrant[]; give?: (node: string, ask: GrantAsk) => Promise<void> } = {}) {
  const asked: GrantAsk[] = [];
  const give = vi.fn(opts.give ?? (async (_n: string, ask: GrantAsk) => { asked.push(ask); }));
  const list = vi.fn(async () => opts.listed ?? []);
  const onDone = vi.fn();
  const onLater = vi.fn();
  act(() => root.render(<TypingRestoreCard machine="n1" machineName="laptop" lost={lost} give={give} list={list} onDone={onDone} onLater={onLater}
    nameOf={(scope) => (scope === 'agent:a-1' ? 'claude · a-1' : 'shop-api')} />));
  return { asked, give, list, onDone, onLater };
}

describe('the card that offers again the typing a restart ended (t-3818)', () => {
  it('lists each grant as it was: who, how far, messages, the time it had left', () => {
    open([agent, project, machine]);
    expect(card()?.querySelector('h2')?.textContent).toBe('Typing ended on laptop');
    expect(card()?.textContent).toContain('laptop was away, and the typing you had allowed there ended meanwhile');
    expect(rows()).toEqual(['claude · a-1 · 42 min left', 'All of shop-api, with messages · 2 h 5 min left', 'All on laptop · 3 min left']);
  });

  it('comes by itself, so a press meant for what lay under it signs nothing (t-18637)', async () => {
    const o = open([agent]);
    const clock = vi.spyOn(performance, 'now');
    const at = performance.now();
    const press = async () => { await act(async () => { button('Allow again')!.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); }); await flush(); };
    await press();
    expect(o.give).not.toHaveBeenCalled();
    clock.mockReturnValue(at + 700);
    await press();
    expect(o.give).toHaveBeenCalledTimes(1);
    clock.mockRestore();
  });

  it('Allow signs each again with the same scope and commands, ending no later than before, and the bars type what waits', async () => {
    const o = open([agent, project]);
    const given: string[] = [];
    const off = onGrantsGiven('n1', () => given.push('n1'));
    vi.setSystemTime(NOW + 2 * MIN);
    await act(async () => { button('Allow again')!.click(); });
    await flush();
    expect(o.list).toHaveBeenCalledWith('n1');
    expect(o.asked.map((a) => [a.scope, a.commands, a.kind])).toEqual([['agent:a-1', ['terminal.input'], 'typing'], ['project:p-9', ['terminal.input', 'agent.prompt'], 'typing']]);
    expect(o.asked[0]!.ttlMs).toBeLessThanOrEqual(agent.expiresAtMs - (NOW + 2 * MIN));
    expect(o.asked[0]!.ttlMs).toBeGreaterThan(agent.expiresAtMs - (NOW + 2 * MIN) - 2000);
    expect(o.asked[1]!.ttlMs).toBeLessThanOrEqual(project.expiresAtMs - (NOW + 2 * MIN));
    expect(given).toEqual(['n1']);
    expect(o.onDone).toHaveBeenCalled();
    expect(card()).toBeNull();
    off();
  });

  it('a grant given again stays given when the window hands the card new objects for it (t-5452, agent-205\'s D1)', async () => {
    // The window builds the card's grants afresh on each render (App's `ownLost`): one it re-rendered while signing is the same grant.
    let release = () => {};
    const give = vi.fn(async () => { await new Promise<void>((r) => { release = r; }); });
    const list = vi.fn(async () => []);
    const onDone = vi.fn();
    const show = () => act(() => root.render(<TypingRestoreCard machine="n1" machineName="laptop" lost={[{ ...agent, commands: [...agent.commands] }]}
      give={give} list={list} onDone={onDone} onLater={() => {}} nameOf={() => 'claude · a-1'} />));
    show();
    await act(async () => { button('Allow again')!.click(); });
    await flush();
    show();
    await act(async () => { release(); });
    await flush();
    show();
    await flush();
    expect(give).toHaveBeenCalledTimes(1);
    expect(onDone).toHaveBeenCalled();
    expect(card()).toBeNull();
  });

  it('signs nothing given again meanwhile (another window, a bar\'s Allow), and one press in a double press', async () => {
    const o = open([agent, project], { listed: [{ grantId: 'x', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 42 * MIN }] });
    await act(async () => { button('Allow again')!.click(); button('Allow again')!.click(); });
    await flush();
    expect(o.list).toHaveBeenCalledTimes(1);
    expect(o.asked.map((a) => a.scope)).toEqual(['project:p-9']);
  });

  it('a failure keeps what was not signed and says so; the next press signs only the rest', async () => {
    let calls = 0;
    const asked: string[] = [];
    const o = open([agent, project], { give: async (_n, ask) => { calls++; if (calls === 2) throw new Error('offline'); asked.push(ask.scope); } });
    await act(async () => { button('Allow again')!.click(); });
    await flush();
    expect(card()?.querySelector('[role="alert"]')?.textContent).toBe('The permission did not go through. Try again.');
    expect(rows()).toEqual(['All of shop-api, with messages · 2 h 5 min left']);
    await act(async () => { button('Allow again')!.click(); });
    await flush();
    expect(asked).toEqual(['agent:a-1', 'project:p-9']);
    expect(o.onDone).toHaveBeenCalled();
  });

  it('Not now drops it; a grant that runs out meanwhile leaves the card, and with none left it closes', async () => {
    const o = open([agent, machine]);
    await act(async () => { button('Not now')!.click(); });
    expect(o.onLater).toHaveBeenCalled();
    await act(async () => { vi.advanceTimersByTime(2 * MIN + 30_000); });
    expect(rows()).toEqual(['claude · a-1 · 40 min left']);
    const p = open([machine]);
    await act(async () => { vi.advanceTimersByTime(2 * MIN + 30_000); });
    expect(card()).toBeNull();
    expect(p.onDone).toHaveBeenCalled();
  });

  it('a press keeps the keyboard where it is (a terminal goes on taking what is typed)', () => {
    open([agent]);
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    button('Allow again')!.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
  });

  it('stops restoring grants when unmounted while list() or give() is in flight', async () => {
    let resolveList!: (rows: readonly ListedGrant[]) => void;
    const give = vi.fn(async () => {});
    act(() => root.render(
      <TypingRestoreCard machine="n1" machineName="laptop" lost={[agent, machine]} nameOf={(s) => s}
        give={give} list={() => new Promise((r) => { resolveList = r; })} onDone={() => {}} onLater={() => {}} />,
    ));
    await act(async () => { button('Allow again')!.click(); });
    act(() => root.unmount());
    await act(async () => { resolveList([]); await Promise.resolve(); await Promise.resolve(); });
    expect(give).not.toHaveBeenCalled();
  });
});
