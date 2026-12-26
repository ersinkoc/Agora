// @vitest-environment jsdom
// Real-machine run 2026-12-03 (RM-20): an agent stopped together with its machine read "Finished" beside its Resume or Start again
// button. It did not finish: the Agents list and its pane say it stopped with its machine, with a neutral mark, never the green check.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { AgentTile } from './AgentTile';
import { ClosedSummary } from './ClosedSummary';
import { shownState } from './StateBadge';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const noop = () => {};
const stopped: AgentTileModel = { id: 'white/agent-2', name: 'shell · rose', kind: 'shell', accent: 'var(--agent-rose)', machine: 'white', machineId: 'white', workspace: '/w', project: 'proj', preview: '',
  state: 'finished', closed: true, endedMs: Date.now() - 60_000, interrupted: { resumable: true, stillRunning: false } };
const done: AgentTileModel = { ...stopped, id: 'white/agent-3', name: 'shell · mint', interrupted: undefined, exitCode: 0 };
const machines = [{ id: 'white', name: 'white', os: 'windows', online: true, agentsRunning: 0, lastSeenMs: Date.now() }] as MachineModel[];

describe('an agent stopped with its machine', () => {
  it('is not called Finished in the Agents list', () => {
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[stopped]} machines={machines} open={[]} current=""
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} onResume={noop} />));
    expect(host.textContent).toContain('Resume');
    expect(host.textContent).toContain('Stopped with its machine');
    expect(host.textContent).not.toContain('Finished');
    expect(host.querySelector('.kit-tone-finished')).toBeNull();
  });

  // The maintainer, 2026-12-07: a sideways scrollbar under the window shell's agent list. The list scrolls only up and down, its rows
  // give way (min-width 0), and Resume and an offline machine's time take at most part of a row. It keeps no scrollbar room while it
  // does not scroll: a stable gutter took 15 px from every row and cut a helper's name below its floor (e2e-helper-rows, t-4097).
  it('never makes the list scroll sideways', () => {
    const away = [{ ...machines[0]!, online: false, lastSeenMs: Date.now() - 3 * 3600_000 }] as MachineModel[];
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[stopped]} machines={away} open={[]} current=""
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} onResume={noop} />));
    const nav = host.querySelector('nav[data-agent-count]') as HTMLElement;
    expect(nav.className).toContain('overflow-y-auto');
    expect(nav.className).toContain('overflow-x-hidden');
    expect(nav.className).not.toContain('scrollbar-gutter');
    const rows = [...host.querySelectorAll<HTMLElement>('button.ide-row')];
    expect(rows.length).toBeGreaterThan(1);
    for (const row of rows) expect(row.className, row.textContent ?? '').toContain('min-w-0');
    const resume = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Resume') as HTMLElement;
    expect(resume.className).toContain('max-w-[50%]');
    // The offline time gives way to the name and the counts (scripts/e2e-agents-list-fit.mjs measures it).
    const seen = host.querySelector('[data-last-seen]') as HTMLElement;
    for (const c of ['min-w-0', 'flex-initial', 'overflow-hidden']) expect(seen.className).toContain(c);
  });

  it('is not called Finished in its pane, while one that ended is', () => {
    act(() => root.render(<ClosedSummary agent={stopped} now={Date.now()} onDismiss={noop} onResume={noop} />));
    expect(host.querySelector('h2')?.nextElementSibling?.textContent).toBe('Stopped with its machine');
    expect(host.textContent).not.toContain('Finished');
    expect(host.querySelector('.text-finished')).toBeNull();
    act(() => root.render(<ClosedSummary agent={done} now={Date.now()} onDismiss={noop} />));
    expect(host.textContent).toContain('Finished');
  });

  it('is drawn idle with its own words wherever its state is shown (tabs, pane bars, tiles)', () => {
    expect(shownState(stopped)).toEqual({ state: 'idle', word: 'Stopped with its machine', short: 'Stopped' });
    expect(shownState(done)).toEqual({ state: 'finished' });
    expect(shownState({ ...stopped, closed: false })).toEqual({ state: 'finished' });
    act(() => root.render(<AgentTile agent={stopped} onOpen={noop} />));
    expect(host.textContent).toContain('Stopped');
    expect(host.textContent).not.toContain('Finished');
  });

  // ADR-0202 decision 3: its process outlived the machine's Agora, so nothing on the screen says it stopped, or when it ended.
  it('is "Still running" everywhere when its process went on, never "Stopped with its machine"', () => {
    const outlived: AgentTileModel = { ...stopped, startedMs: Date.now() - 3600_000, interrupted: { resumable: true, stillRunning: true, kept: true } };
    expect(shownState(outlived)).toEqual({ state: 'unknown', word: 'Still running', short: 'Still running' });
    act(() => root.render(<ClosedSummary agent={outlived} now={Date.now()} onDismiss={noop} onResume={noop} />));
    expect(host.querySelector('h2')?.nextElementSibling?.textContent).toBe('Still running');
    expect(host.textContent).toContain('It is still running. Agora takes it up');
    for (const word of ['Stopped with', 'Ended', 'Ran for']) expect(host.textContent).not.toContain(word);
    act(() => root.render(<AgentTile agent={outlived} onOpen={noop} />));
    expect(host.textContent).toContain('Still running');
    expect(host.textContent).not.toContain('Stopped');
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[outlived]} machines={machines} open={[]} current=""
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} onResume={noop} />));
    const row = [...host.querySelectorAll('.ide-row')].find((r) => r.textContent?.includes('shell · rose'));
    expect(row?.textContent).toContain('Still running');
    expect(row?.textContent).not.toContain('Stopped');
    // One that did stop still says when it ended.
    act(() => root.render(<ClosedSummary agent={{ ...stopped, startedMs: Date.now() - 3600_000 }} now={Date.now()} onDismiss={noop} onResume={noop} />));
    for (const word of ['Ended', 'Ran for']) expect(host.textContent).toContain(word);
  });

  // Real-machine run 2026-12-03 (macOS F10): rm-acp's pane said "Resume continues its conversation", but an ACP agent that cannot load
  // its session starts a new one. Only a terminal kind (its manifest's resume command) is said to continue it for certain.
  it('says what Resume does for its kind', () => {
    const note = (interrupted: AgentTileModel['interrupted']) => {
      act(() => root.render(<ClosedSummary agent={{ ...stopped, interrupted }} now={Date.now()} onDismiss={noop} onResume={noop} />));
      return host.textContent ?? '';
    };
    expect(note({ resumable: true, chatResume: true })).toContain('asks the agent to load its conversation; an agent that cannot starts a new one');
    expect(note({ resumable: true })).toContain('asks the agent to load its conversation'); // the kind is not known here
    expect(note({ resumable: true, chatResume: false })).toContain('Resume continues its conversation in the same folder.');
    expect(note({ resumable: false })).toContain('Start again opens a new one');
  });
});

// ADR-0060 Amendment C: an agent that ended (stopped by a person, or by itself) and that its machine still keeps can be resumed.
describe('an ended agent its machine still keeps', () => {
  const ended: AgentTileModel = { ...done, id: 'white/agent-4', restartable: { resumable: true } };
  it('offers Resume in its pane, and sends the resume of its own session', () => {
    const asked: string[] = [];
    act(() => root.render(<ClosedSummary agent={ended} now={Date.now()} onDismiss={noop} onResume={(a) => asked.push(a)} />));
    const resume = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Resume') as HTMLElement;
    expect(resume).toBeTruthy();
    act(() => { resume.click(); });
    expect(asked).toEqual(['resume']);
    expect(host.textContent).toContain('picks up its conversation');
    expect(host.textContent).toContain('Finished');
  });
  it('offers nothing when the machine holds no session of its own, or when it says nothing', () => {
    for (const agent of [{ ...ended, restartable: { resumable: false } }, done]) {
      act(() => root.render(<ClosedSummary agent={agent} now={Date.now()} onDismiss={noop} onResume={noop} />));
      expect([...host.querySelectorAll('button')].some((b) => b.textContent === 'Resume')).toBe(false);
    }
  });
});

it('shows the reason in the list and the pane, keeping the existing actions', () => {
  const a = { ...stopped, interrupted: { resumable: true, reasonKey: 'interrupted-over-limit' } };
  act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[a]} machines={machines} open={[]} current=""
    projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} onResume={noop} />));
  expect(host.textContent).toContain('More agents waited');
  act(() => root.render(<ClosedSummary agent={a} now={Date.now()} onDismiss={noop} onResume={noop} />));
  expect(host.textContent).toContain('More agents waited');
  expect(host.textContent).toContain('Resume');
  expect(host.querySelector('[role=alert]')).toBeNull();
});

it('explains a missing session once and only names Start again when offered', () => {
  const agent = { ...stopped, interrupted: { resumable: false, reasonKey: 'interrupted-no-session' } };
  for (const onResume of [noop, undefined]) {
    act(() => root.render(<ClosedSummary agent={agent} now={Date.now()} onDismiss={noop} onResume={onResume} />));
    expect(host.textContent?.match(/conversation cannot be continued/g)).toHaveLength(1);
    expect(host.textContent?.includes('Start again')).toBe(!!onResume);
  }
});
