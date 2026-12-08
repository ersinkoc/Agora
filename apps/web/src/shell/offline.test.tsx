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
  terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} shell />));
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

  it('shows no card while it is only connecting', () => {
    draw('connecting');
    expect(card()).toBeNull();
    expect(linkMark()).toBe('connecting');
  });
});
