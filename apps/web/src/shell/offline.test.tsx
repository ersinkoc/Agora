// @vitest-environment jsdom
// t-4151 (notes-199.md, Agents offline): while the window's link is down, one calm card over the Agents list says the agents keep running
// on their machines and since when the view is old; the shell marks the link so the list and the panes are dimmed. Back to live, the
// card goes and the time is forgotten.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
});

const draw = (link: 'live' | 'offline' | 'connecting') => act(() => root.render(<Console agents={[agent('n1/a')]} machines={[]} approvals={[]} messages={[]}
  terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} />));
const card = () => host.querySelector<HTMLElement>('aside.shell-side [data-offline-card]');
const linkMark = () => host.querySelector<HTMLElement>('.shell')?.dataset.link;

describe('the shell while the link is down (t-4151)', () => {
  it('says over the Agents list that the agents keep running and since when the view is old, and marks the shell offline', () => {
    vi.setSystemTime(new Date(2026, 11, 7, 9, 5));
    draw('live');
    expect(card()).toBeNull();
    expect(linkMark()).toBe('live');
    vi.setSystemTime(new Date(2026, 11, 7, 9, 12));
    draw('offline');
    expect(linkMark()).toBe('offline');
    const time = new Intl.DateTimeFormat('en', { timeStyle: 'short' }).format(new Date(2026, 11, 7, 9, 12));
    expect(card()?.getAttribute('role')).toBe('status');
    expect(card()?.textContent).toBe(`Your agents keep running on their machines. This view is from ${time}.`);
    // The top bar says it in one word that never wraps, its sentence kept as the tooltip and for a screen reader.
    const chip = host.querySelector<HTMLElement>('.shell-top [data-link-state="offline"]');
    expect(chip?.querySelector('.shell-top__label')?.textContent).toBe('Offline');
    expect(chip?.getAttribute('title')).toBe('Cannot reach your Agora. Retrying…');
    expect(chip?.querySelector('.sr-only')?.textContent).toBe('Cannot reach your Agora. Retrying…');
    // Later renders keep the time the link went down, not the time of the render.
    vi.setSystemTime(new Date(2026, 11, 7, 9, 40));
    draw('offline');
    expect(card()?.textContent).toContain(time);
    // Back to live: the card goes, and a later outage starts its own time.
    draw('live');
    expect(card()).toBeNull();
    expect(linkMark()).toBe('live');
  });

  it('announces one loss through retries and re-arms only after recovery', () => {
    draw('live');
    const region = () => host.querySelector('[data-link-notice][aria-live="polite"]');
    const mounted = region();
    expect(mounted?.textContent).toBe('');
    draw('connecting');
    expect(region()?.textContent).toBe('');
    draw('offline');
    expect(region()).toBe(mounted);
    const message = region()?.firstElementChild;
    expect(message?.textContent).toBe('Cannot reach your Agora. Retrying…');
    for (const link of ['connecting', 'offline', 'offline'] as const) {
      draw(link);
      expect(region()?.firstElementChild).toBe(message);
    }
    draw('live');
    expect(region()?.textContent).toBe('');
    draw('offline');
    expect(region()?.firstElementChild).not.toBe(message);
    expect(region()?.textContent).toBe('Cannot reach your Agora. Retrying…');
  });

  it('shows no card while it is only connecting', () => {
    draw('connecting');
    expect(card()).toBeNull();
    expect(linkMark()).toBe('connecting');
  });
});

// t-5476 (agent-207's t-5390 offline shot): the agent's pane asked for its helper permissions with the link down and said "Could not read
// or change the helper permissions." The window cannot ask then; that is no failure, and the pane says nothing about it.
describe('the agent pane\'s helper permissions while the link is down (t-5476)', () => {
  const failed = 'Could not read or change the helper permissions.';
  const drawWith = (link: 'live' | 'offline', helperGrants: () => Promise<never>) => act(() => root.render(<Console agents={[agent('n1/a')]} machines={[]} approvals={[]}
    messages={[]} terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} helperGrants={helperGrants} revokeGrant={async () => {}} />));
  const settle = async () => { for (let i = 0; i < 5; i++) await act(async () => { await Promise.resolve(); }); };

  it('says nothing while offline, and a failure once live again is said as before', async () => {
    const reads = vi.fn(() => Promise.reject(new Error('link down')));
    drawWith('offline', reads);
    await settle();
    expect(host.querySelector('[aria-label="Helper permissions"]')).toBeNull();
    expect(host.textContent).not.toContain(failed);
    expect(reads).not.toHaveBeenCalled();
    drawWith('live', reads);
    await settle();
    expect(reads).toHaveBeenCalled();
    expect(host.textContent).toContain(failed);
  });

  // t-10652 (agent-134's Windows run of e2e-hub-restart): after a hub restart the window is live again before the agent's machine is
  // (its node still dialling the new hub). A read then fails, and the line stayed until the page was opened again. The pane waits for
  // the machine and reads once it is back.
  it('waits for the agent\'s machine while it is away, and reads once it is back', async () => {
    const machine = (online: boolean) => ({ id: 'n1', name: 'laptop', os: 'linux' as const, online, agentsRunning: 1, lastSeenMs: 0 });
    // The machine answers only while it is there.
    let there = false;
    const reads = vi.fn(() => there ? Promise.resolve([]) : Promise.reject(new Error('machine away')));
    const drawMachine = (online: boolean) => act(() => root.render(<Console agents={[agent('n1/a')]} machines={[machine(online)]} approvals={[]}
      messages={[]} terminalFor={() => demoSource('x')} onOpen={() => {}} link="live" helperGrants={reads} revokeGrant={async () => {}} />));
    drawMachine(false);
    await settle();
    expect(host.textContent).not.toContain(failed);
    there = true;
    drawMachine(true);
    await settle();
    expect(reads).toHaveBeenCalled();
    expect(host.textContent).not.toContain(failed);
  });

  it('says in the agent\'s box that it waits for its machine while that is away (t-10673)', () => {
    const machine = (online: boolean) => ({ id: 'n1', name: 'laptop', os: 'linux' as const, online, agentsRunning: 1, lastSeenMs: 0 });
    const chat = { ...agent('n1/a'), terminal: false };
    const drawMachine = (online: boolean) => act(() => root.render(<Console agents={[chat]} machines={[machine(online)]} approvals={[]}
      messages={[]} terminalFor={() => demoSource('x')} onOpen={() => {}} link="live" sendPrompt={async () => true} />));
    drawMachine(false);
    expect(host.querySelector('[data-machine-away]')).not.toBeNull();
    drawMachine(true);
    expect(host.querySelector('[data-machine-away]')).toBeNull();
  });
});
