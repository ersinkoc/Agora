// @vitest-environment jsdom
// t-14016: after a machine's restart the phone lists the agents it interrupted apart, once, under their machine, each with the wide window's
// one action (Resume, or Start again), as the wide window's list does; a tap on the row still opens the agent; "Needs you" stays above.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const agent = (n: number, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/a${n}`, name: `claude · c${n}`, accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '', ...over });
const stopped = (n: number, over: Partial<NonNullable<AgentTileModel['interrupted']>> = {}) =>
  agent(n, { closed: true, state: 'finished', interrupted: { resumable: true, stillRunning: false, ...over } as AgentTileModel['interrupted'] });
const draw = (agents: AgentTileModel[], over: Partial<Parameters<typeof PhoneHome>[0]> = {}) =>
  act(() => root.render(<PhoneHome agents={agents} machines={machines} approvals={[]} onResolve={async () => undefined} link="live" onOpen={() => undefined} {...over} />));
const group = () => host.querySelector('[data-phone-interrupted]');
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

it('lists an interrupted agent once, in its own group under its machine', () => {
  draw([agent(1), stopped(2), agent(3, { closed: true, state: 'finished' })], { onResume: async () => undefined });
  expect(group()?.getAttribute('aria-label')).toBe('Stopped when the machine shut down');
  expect(host.textContent?.split('claude · c2').length).toBe(2);
  expect(group()?.textContent).toContain('claude · c2');
  expect(group()?.textContent).not.toContain('claude · c3'); // an agent that simply ended stays with the others
});

it("its action is the wide list's: Resume, or Start again; none while the old process still runs", async () => {
  const onResume = vi.fn(async () => undefined);
  draw([stopped(1), stopped(2, { resumable: false }), stopped(3, { stillRunning: true })], { onResume });
  const chips = [...host.querySelectorAll<HTMLButtonElement>('[data-phone-resume]')];
  expect(chips.map((b) => b.textContent)).toEqual(['Resume', 'Start again']);
  act(() => chips[0]!.click());
  await flush();
  expect(onResume).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'n1/a1' }), 'resume');
  act(() => chips[1]!.click());
  await flush();
  expect(onResume).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'n1/a2' }), 'again');
});

it('a tap on the rest of the row opens the agent, as any row', () => {
  const onOpen = vi.fn();
  draw([stopped(1)], { onResume: async () => undefined, onOpen });
  act(() => group()!.querySelector<HTMLButtonElement>('.phone-row')!.click());
  expect(onOpen).toHaveBeenCalledWith('n1/a1');
});

it("says why under the row when the machine refused, and a viewer gets the group without actions", async () => {
  draw([stopped(1)], { onResume: async () => 'node.offline' });
  act(() => host.querySelector<HTMLButtonElement>('[data-phone-resume]')!.click());
  await flush();
  expect(group()?.querySelector('[role=alert]')?.textContent).toBe('That machine is offline. Try again when it is connected.');
  draw([stopped(1)]);
  expect(group()).not.toBeNull();
  expect(host.querySelector('[data-phone-resume]')).toBeNull();
});

it('with twenty interrupted agents "Needs you" stays above them', () => {
  const many = Array.from({ length: 20 }, (_, i) => stopped(i + 10));
  draw([agent(1, { state: 'needs-you' }), ...many], { onResume: async () => undefined });
  const needs = host.querySelector('[data-phone-needs]');
  expect(needs).not.toBeNull();
  expect(needs!.compareDocumentPosition(group()!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

it("the phone's Agents list (the window's Explorer) has the same action now", async () => {
  const onResume = vi.fn(async () => undefined);
  draw([stopped(1)], { view: 'agents', onResume });
  const chip = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Resume');
  expect(chip).toBeDefined();
  act(() => chip!.click());
  await flush();
  expect(onResume).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/a1' }), 'resume');
});

it("its row leaves the state to the heading: no pill or chevron to see, the whole name, and a reader still hears the state", () => {
  draw([stopped(1, { resumable: false }), agent(2)], { onResume: async () => undefined });
  const g = group()!;
  expect(g.querySelector('h3')?.textContent).toBe('Stopped when the machine shut down');
  const row = g.querySelector<HTMLButtonElement>('.phone-row')!;
  expect(row.querySelector('.kit-pill')).toBeNull();
  expect(row.lastElementChild?.tagName).not.toBe('svg');
  expect(row.querySelector('.phone-row__name')?.className).not.toMatch(/truncate|line-clamp/);
  expect(g.closest('section')?.querySelector('h2 .wrap-anywhere')).toBeTruthy();
  expect(row.querySelector('.sr-only')?.textContent).toBeTruthy();
  // A row outside the group keeps its pill and chevron.
  const other = [...host.querySelectorAll<HTMLButtonElement>('.phone-row')].find((b) => b.textContent?.includes('claude · c2'))!;
  expect(other.querySelector('.kit-pill')).not.toBeNull();
  expect(other.lastElementChild?.tagName).toBe('svg');
});

it('shows why each agent is waiting without adding an alert or requiring a Resume button', () => {
  draw([stopped(1, { reasonKey: 'interrupted-cooldown' }), stopped(2, { reasonKey: 'resume-failed-folder' })]);
  expect(group()?.textContent).toContain('shortly before');
  expect(group()?.textContent).toContain('another project');
  expect(group()?.querySelector('[role=alert]')).toBeNull();
});
