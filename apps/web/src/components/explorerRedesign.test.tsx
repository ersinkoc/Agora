// @vitest-environment jsdom
// Redesign PR 7 (ADR-0102): the Agents list, the pane tabs and bars, and the file rows. Who an agent is shows as its avatar wherever it is
// named; the row, tab or file in front is an accent tint, never a bar on one edge; a narrow pane keeps the avatar and the name (and below a
// threshold the avatar, with the name as its tooltip and accessible name). jsdom computes no layout and no Tailwind, so this pins the markup
// and the stylesheet rules; scripts/e2e-explorer-no-bars.mjs measures the real thing in Chromium.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import * as avatars from './kit/AgentAvatar';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WindowCutOff } from '../net/agentLife';
import * as agentRoles from './useAgentRole';
import { languageReady, setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { agora } from '../gen/agora.js';
import { applyEvent, emptyView, tiles, type MachineModel } from '../net/view';
import { Workspace } from '../layout/Workspace';
import { barePanels } from '../layout/testPanels';
import { reduce, workspaceOf, type Action, type Workspace as WorkspaceState } from '../layout/engine';
import { LAYOUT_VERSION } from '../layout/tree';
import { panelRegistry, type PanelDef, type PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { AnswerGuard } from './useAnswerGuard';
import { saveCards } from './cardLayouts';
import { Explorer } from './Explorer';
import { FileManager } from './FileManager';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const key = (el: Element, k: string) => act(() => { el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });
const base = { machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', preview: '' } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'claude · amber', kind: 'claude', accent: 'var(--agent-amber)', state: 'needs-you', filesChanged: 6 },
  { ...base, id: 'laptop/a2', name: 'codex · teal', accent: 'var(--agent-teal)', state: 'working', skipsPermissions: true },
  { ...base, id: 'laptop/a3', name: 'gemini · rose', kind: 'gemini', accent: 'var(--agent-rose)', state: 'finished', closed: true, exitCode: 1, endedMs: Date.now() - 60_000 },
];
const machines: MachineModel[] = [
  { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now() },
  { id: 'win', name: 'win', os: 'windows', online: false, agentsRunning: 0, lastSeenMs: Date.now() - 2 * 3600_000 },
] as MachineModel[];
const noop = () => {};

// The Workspace dispatches actions; this applies them with the real engine.
function useStateRef(ws: WorkspaceState): [WorkspaceState, (a: Action) => void] {
  const [s, set] = useState(ws);
  return [s, (a) => set((cur) => reduce(cur, a))];
}

describe('an Agents-list row', () => {
  const render = () => act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={['laptop/a1']} current="laptop/a1"
    projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));

  it('refreshes the context bar and tooltip when only a usage report changes', () => {
    const view = emptyView();
    applyEvent(view, 1, agora.v1.Event.create({ producerId: 'laptop', seq: 1, agentStarted: { agentId: 'a1', nodeId: 'laptop', kind: 'acp' } }));
    const report = (seq: number, contextTokens: number) => {
      applyEvent(view, seq, agora.v1.Event.create({ producerId: 'laptop', seq,
        agentUsageReported: { agentId: 'a1', contextTokens, contextWindow: 200_000 } }));
      act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={tiles(view)} machines={machines} open={[]}
        projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
      return host.querySelector('[data-agent-context] [role="meter"]');
    };
    expect(report(2, 50_000)?.getAttribute('aria-valuenow')).toBe('25');
    const previous = tiles(view)[0]?.session;
    const meter = report(3, 84_000);
    expect(previous?.contextTokens).toBe(50_000);
    expect(meter?.getAttribute('aria-valuenow')).toBe('42');
    expect(meter?.getAttribute('title')).toBe('Context 84K of 200K (42%)');
  });

  it('only redraws the changed default face when one agent changes', () => {
    const avatar = vi.spyOn(avatars, 'AgentAvatar');
    try {
      const draw = (second: string, freely = true) => act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()}
        fleet={[{ ...fleet[0]!, state: 'working' }, { ...fleet[1]!, name: second, skipsPermissions: freely }]} machines={machines} open={[]}
        projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
      draw('original');
      expect(host.querySelectorAll('[data-agent-row]')).toHaveLength(2);
      avatar.mockClear();
      draw('updated');
      expect(host.querySelector('[data-agent-row="laptop/a2"] [data-no-ask]')).not.toBeNull();
      expect(host.querySelector('[data-agent-row="laptop/a2"]')?.textContent).toContain('updated');
      expect(avatar.mock.calls.map(([p]) => p.accent)).toEqual([fleet[1]!.accent]);
      avatar.mockClear();
      draw('updated', false);
      expect(avatar.mock.calls.map(([p]) => p.accent)).toEqual([fleet[1]!.accent]);
      expect(host.querySelector('[data-agent-row="laptop/a2"] [data-no-ask]')).toBeNull();
    } finally { avatar.mockRestore(); }
  });

  it('updates state, age, lost link, machine, role, language and ask details on the default face', async () => {
    const clock = vi.spyOn(Date, 'now').mockReturnValue(600_000);
    const roles = vi.spyOn(agentRoles, 'useAgentRoles').mockReturnValue(new Map());
    const draw = (change: Partial<AgentTileModel> = {}, stale = false, doing?: string) =>
      act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} machines={machines} open={[]} stale={stale}
        fleet={[{ ...fleet[1]!, since: 480_000, ...change }]} doingOf={() => doing}
        projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
    const words = () => host.querySelector('[data-agent-state-words]')?.textContent;
    try {
      draw();
      expect(words()).toContain('2 min');
      clock.mockReturnValue(660_000);
      draw();
      expect(words()).toContain('3 min');
      draw({}, true);
      expect(words()).toBe('Working');
      draw({ away: true });
      expect(words()).toBe('Machine away');
      draw({ state: 'idle' });
      expect(words()).toContain('Idle');
      draw({ state: 'needs-you' }, false, 'first');
      expect(host.querySelector('[data-agent-doing]')?.textContent).toBe('first');
      draw({ state: 'needs-you' }, false, 'next');
      expect(host.querySelector('[data-agent-doing]')?.textContent).toBe('next');
      draw();
      roles.mockReturnValue(new Map([['laptop/a2', { role: 'leader' as const }]]));
      draw();
      expect(host.querySelector('[data-agent-row]')?.textContent).toContain('Leader');
      const english = words();
      await act(async () => { setLanguage('tr'); await languageReady(); });
      draw();
      expect(words()).not.toBe(english);
      expect(words()).toContain(t('state-working'));
    } finally {
      roles.mockRestore();
      clock.mockRestore();
      await act(async () => { setLanguage('en'); await languageReady(); });
    }
  });

  it('keeps unread counts current on a selected inbox layout', async () => {
    const classic = { selected: 'classic', custom: [] };
    const inbox = { selected: 'inbox', custom: [] };
    const draw = (unreadMessages: number) => act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()}
      fleet={[{ ...fleet[1]!, unreadMessages }]} machines={machines} open={[]}
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
    draw(1);
    try {
      await act(async () => { await saveCards(classic, inbox, new Set()); });
      expect(host.querySelector('[data-fact=mail]')?.textContent).toContain('1');
      draw(7);
      expect(host.querySelector('[data-fact=mail]')?.textContent).toContain('7');
    } finally {
      await act(async () => { await saveCards(inbox, classic, new Set()); });
    }
  });

  it('updates the ring on its own tick, activity, a running job, loss of our link and a new sign of work', () => {
    vi.useFakeTimers();
    vi.setSystemTime(600_000);
    const life = { signMs: 485_000, cpuMs: 600_000, tells: true };
    const draw = (change: Partial<AgentTileModel> = {}, lost = false) => act(() => root.render(
      <WindowCutOff.Provider value={lost}>
        <Explorer by="machine" onBy={noop} spread={new Map()} machines={machines} open={[]}
          fleet={[{ ...fleet[1]!, life, terminal: false, ...change }]}
          projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />
      </WindowCutOff.Provider>));
    const ring = () => host.querySelector('[data-agent-row] [data-ring]')?.getAttribute('data-ring');
    const words = () => host.querySelector('[data-agent-row] [data-quiet]')?.textContent;
    try {
      draw();
      expect(ring()).toBe('working');
      act(() => { vi.advanceTimersByTime(10_000); });
      expect(ring()).toBe('quiet');
      expect(words()).toContain('2 min');
      draw({ terminal: true });
      expect(words()).toBeUndefined();
      draw({ terminal: true, activity: { tool: 'lint', path: '', step: '', sinceMs: 480_000, cut: false } });
      expect(words()).toContain('lint');
      draw({ jobs: { running: 1, waiting: 0 } });
      expect(ring()).toBe('working');
      draw();
      expect(ring()).toBe('quiet');
      draw({}, true);
      expect(ring()).toBe('away');
      draw({ life: { ...life, signMs: 610_000 } });
      expect(ring()).toBe('working');
      expect(words()).toBeUndefined();
    } finally { vi.useRealTimers(); }
  });

  it('uses the result layout in Closed only when requested, preserving the failure mark and dismiss action', async () => {
    const classic = { selected: 'classic', custom: [] };
    const outcome = { selected: 'outcome', custom: [] };
    render();
    try {
      await act(async () => { await saveCards(classic, outcome, new Set()); });
      const row = host.querySelector('section[aria-label="Closed"] li')!;
      expect(row.querySelector('[data-fact=exit]')?.textContent).toContain('1');
      expect(row.querySelector('.kit-tone-danger')).not.toBeNull();
      expect(row.querySelectorAll('button').length).toBeGreaterThan(1);
      expect(host.querySelector('[data-agent-row] [data-fact=exit]')).toBeNull();
    } finally {
      await act(async () => { await saveCards(outcome, classic, new Set()); });
    }
  });

  it('leads with the avatar and trails the bare red bolt and the state; the changed files are words in its tooltip (t-4238)', () => {
    render();
    const row = host.querySelector<HTMLElement>('[data-agent-row="laptop/a1"]') as HTMLElement;
    // t-13513: the logo in its state's ring, which took the place of the mark at the row's end.
    const ring = row.firstElementChild as HTMLElement;
    expect(ring.dataset.ring).toBe('needs-you');
    const avatar = ring.querySelector('.kit-avatar') as HTMLElement;
    expect(avatar.querySelector('.kit-avatar__icon')).not.toBeNull(); // claude's mark
    expect(avatar.style.getPropertyValue('--avatar')).toBe('var(--agent-amber)');
    expect(avatar.querySelector('.kit-avatar__dot')).not.toBeNull(); // needs you
    // t-4238: the cryptic ±6 left line two; the card's tooltip says it in words.
    expect(row.querySelector('[data-files-changed]')).toBeNull();
    expect(row.title).toContain('6 files changed');
    expect(row.innerHTML).not.toContain('text-needs-you'); // nothing on the card is amber text
    expect(row.querySelector('.kit-mark')).toBeNull();
    expect(row.querySelector('[data-agent-state-words]')?.textContent).toMatch(/^Needs you/); // the word stays for screen readers
    expect(row.getAttribute('aria-current')).toBe('true');
    expect(row.getAttribute('aria-pressed')).toBe('true');
    // A kind the node did not report comes from the name; the bolt is a bare icon (no chip), still one sign with its meaning as its name.
    const other = host.querySelector<HTMLElement>('[data-agent-row="laptop/a2"]') as HTMLElement;
    expect(other.querySelector('.kit-avatar__icon')).not.toBeNull();
    const bolt = other.querySelector('[data-no-ask]') as HTMLElement;
    expect(bolt.className).toContain('text-risk');
    expect(bolt.className).not.toContain('ide-chip');
    expect(bolt.getAttribute('aria-label')).toMatch(/^Runs without asking: /);
  });

  it('says on line two what the agent is doing, after its state, with hidden characters shown', () => {
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]}
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop}
      doingOf={(a) => a.id === 'laptop/a1' ? 'wants to run a command' : a.id === 'laptop/a2' ? 'Fix the lo\u202egin' : undefined} />));
    const one = host.querySelector<HTMLElement>('[data-agent-row="laptop/a1"]') as HTMLElement;
    const facts = one.querySelector('[data-agent-facts]') as HTMLElement;
    expect(facts.querySelector('[data-agent-state-words]')?.nextElementSibling?.textContent).toBe('wants to run a command');
    const two = host.querySelector<HTMLElement>('[data-agent-row="laptop/a2"]') as HTMLElement;
    expect(two.getAttribute('title')).toContain('Fix the lo\\u{202e}gin');
    expect(two.querySelector('[data-agent-doing]')).toBeNull();
    // No doingOf (a window without boards or approvals): no empty element.
    render();
    expect(host.querySelector('[data-agent-doing]')).toBeNull();
  });

  it('says an offline machine is "offline · 2 hr", keeps the words in its tooltip, and Closed has a ghost Clear', () => {
    render();
    const win = host.querySelector('[data-machine-id="win"]') as HTMLElement;
    expect(win.querySelector('[data-last-seen]')?.textContent).toBe('offline · 2 hr');
    expect(win.querySelector('button')?.title).toBe('Offline · last seen 2 hours ago');
    const clear = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === 'Clear') as HTMLButtonElement;
    expect(clear.classList.contains('kit-btn--ghost')).toBe(true);
    expect(clear.getAttribute('aria-label')).toBe('Clear closed');
    const closed = host.querySelector('section[aria-label="Closed"] li button') as HTMLElement;
    expect(closed.querySelector('.kit-avatar__icon')).not.toBeNull();
    expect(closed.querySelector('.kit-tone-danger')).not.toBeNull(); // ended with an error: the one red (ADR-0102)
  });

  it('makes node-supplied machine, folder, agent, helper, and branch labels visible', () => {
    const shown: AgentTileModel = { ...fleet[0]!, name: 'clau\u3164de\u202e', machine: 'lap\u034ftop', project: 'lo\u2066gin', workspace: 'wo\u200brk', branch: 'fi\ue000x', parentName: 'par\u0007ent' };
    const hiddenMachines: MachineModel[] = [{ ...machines[0]!, name: shown.machine }];
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[shown]} machines={hiddenMachines} open={[]} projects={[]} project=""
      onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
    const row = host.querySelector<HTMLElement>('[data-agent-row]')!;
    expect(row.textContent).toContain('clau\\u{3164}de\\u{202e}');
    expect(row.textContent).toContain('par\\u{7}ent');
    expect(row.title).toContain('fi\\u{e000}x');
    expect(host.querySelector('[data-machine-id]')?.textContent).toContain('lap\\u{34f}top');
    expect(host.querySelector('[data-machine-id]')?.textContent).toContain('lo\\u{2066}gin');
  });

  it('verifies explorer labels while opening the raw agent identity', () => {
    const toggled: string[] = [];
    for (const [char, escaped] of [['\u061c', '\\u{61c}'], ['\u0001', '\\u{1}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      const shown: AgentTileModel = { ...fleet[0]!, id: `raw${char}id`, name: `co${char}dex`, machine: `ma${char}chine`, project: `pro${char}ject`, workspace: `wo${char}rk`, branch: `br${char}anch`, parentName: `par${char}ent` };
      act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={[shown]} machines={[{ ...machines[0]!, id: shown.machineId!, name: shown.machine }]} open={[]} projects={[]} project=""
        onProject={noop} onToggle={(id) => toggled.push(id)} onCollapse={noop} onDismiss={noop} />));
      const row = host.querySelector<HTMLButtonElement>('[data-agent-row]')!;
      for (const [start, end] of [['co', 'dex'], ['par', 'ent'], ['br', 'anch']] as const) expect(`${row.textContent} ${row.title}`).toContain(`${start}${escaped}${end}`);
      expect(host.querySelector('[data-machine-id]')?.textContent).toContain(`ma${escaped}chine`);
      expect(host.querySelector('[data-machine-id]')?.textContent).toContain(`pro${escaped}ject`);
      act(() => row.click());
      expect(toggled.at(-1)).toBe(shown.id);
    }
  });
});

describe('pane tabs and bars', () => {
  const tabs = (ids: string[]) => ({ type: 'tabs' as const, active: 0, children: ids.map((id) => ({ type: 'pane' as const, id: `p-${id}`, panel: 'agent', bind: { agent: `laptop/${id}` } })) });
  // One panel, the agent's own view, drawn as its name: the pane bars are what this pins.
  const panels = panelRegistry<PanelDef>([{ id: 'agent', label: 'layout-panel-agent', kind: 'agent', binds: 'agent', streams: true, render: ({ agent }) => <p>{agent?.name}</p> }]);
  const panelState: PanelState = { fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' };
  const none = () => {};
  const actions: HostActions = { openAgent: none, openFromHome: none, openTool: none, review: none, history: none, browse: none, showNeeds: none, showChanges: none, dismiss: none, answers: {} as AnswerGuard, chat: {} };
  function Harness({ ws, registry = panels, with: more = {} }: { ws: WorkspaceState; registry?: typeof panels; with?: Partial<HostActions> }) {
    const [state, setState] = useStateRef(ws);
    return <div style={{ position: 'relative', width: 600, height: 400 }}>
      <Workspace ws={state} dispatch={(a: Action) => setState(a)} fleet={fleet} bindings={{ attention: new Map() }} narrow={false}
        panels={registry} state={panelState} sources={{}} actions={{ ...actions, ...more }} terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={null} />
    </div>;
  }
  const split = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [tabs(['a1', 'a2']), { type: 'pane', id: 'p-solo', panel: 'agent', bind: { agent: 'laptop/a2' } }] } });

  // t-3977 (the pane strip): the agent's views are one segmented control that switches what the pane shows, the one shown pressed.
  // t-4359: it is the pane's head card's, under the strip, its views named.
  it('switches a pane between the agent and its files and changes with one segmented control', () => {
    const tool = (id: string, label: string): PanelDef => ({ id, label, kind: 'tool', binds: 'agent', streams: false, render: ({ agent }) => <p data-tool-view={id}>{agent?.name}</p> });
    const withTools = panelRegistry<PanelDef>([
      { id: 'agent', label: 'layout-panel-agent', kind: 'agent', binds: 'agent', streams: true, render: ({ agent }) => <p>{agent?.name}</p> },
      tool('files', 'console-files'), tool('changes', 'ide-tab-changes'),
    ]);
    act(() => root.render(<Harness ws={split} registry={withTools} />));
    const solo = () => host.querySelector<HTMLElement>('[data-pane="p-solo"] [data-bar-folded]') as HTMLElement;
    const views = () => [...host.querySelectorAll<HTMLElement>('[data-pane="p-solo"] [data-pane-head] [data-pane-views] button')];
    expect(solo().querySelector('[data-pane-views]')).not.toBeNull(); // t-4420: the solo pane's card is its bar
    expect(views().map((b) => [b.dataset.paneView, b.getAttribute('aria-pressed'), b.textContent])).toEqual([
      ['agent', 'true', 'Terminal'], ['files', 'false', 'Files'], ['changes', 'false', 'Changes'],
    ]);
    act(() => views()[1]?.click());
    expect(views().map((b) => b.getAttribute('aria-pressed'))).toEqual(['false', 'true', 'false']);
    expect(host.querySelector('[data-tool-view="files"]')?.textContent).toBe('codex · teal');
    // ⋯ holds what left the bar and the agent's row: About, repository history, the layout, the agent's own items, Reopen and Close pane last.
    const more = solo().querySelector<HTMLElement>('[aria-haspopup=menu]') as HTMLElement;
    act(() => more.click());
    const rows = [...document.querySelectorAll<HTMLElement>('[role^=menuitem]')].map((r) => r.textContent ?? '');
    const at = (word: string) => rows.findIndex((r) => r.includes(word));
    for (const word of ['History', 'Split right', 'Split down', 'Copy agent name', 'Reopen closed tab', 'Close pane']) expect(at(word), word).toBeGreaterThanOrEqual(0);
    expect(at('About this agent')).toBe(0);
    expect(at('History')).toBe(1);
    expect(at('Close pane')).toBe(rows.length - 1);
  });

  // t-3977 (the pane strip): ⋯ holds what the agent's own row offered. Close agent is last and the one danger, offered only where the
  // window's actions can end an agent; a pane that shows a live terminal has the terminal's choices under its own heading.
  it('ends an agent and sets its terminal from the pane\'s ⋯ only where the window can', () => {
    const rowsOf = (closeAgent?: HostActions['closeAgent']) => {
      act(() => root.render(<Harness ws={split} with={closeAgent ? { closeAgent } : {}} />));
      const solo = host.querySelector<HTMLElement>('[data-pane="p-solo"] [data-bar-folded]') as HTMLElement;
      const trigger = solo.querySelector<HTMLElement>('[aria-haspopup=menu]') as HTMLElement;
      act(() => trigger.click());
      const rows = [...document.querySelectorAll<HTMLElement>('[role^=menuitem]')].map((r) => ({ text: r.textContent ?? '', danger: r.className.includes('danger') || r.hasAttribute('data-danger') }));
      act(() => trigger.click());
      return rows;
    };
    const without = rowsOf();
    expect(without.some((r) => r.text.includes('Close agent'))).toBe(false);
    for (const word of ['Smaller text', 'Larger text', 'Row height', 'Lines of history kept']) expect(without.some((r) => r.text.includes(word)), word).toBe(true);
    const withClose = rowsOf(async () => undefined);
    const last = withClose.at(-1);
    expect(last?.text).toContain('Close agent');
    expect(last?.danger).toBe(true);
  });

  it('names each agent tab with its avatar and its whole name, in its tooltip too', () => {
    act(() => root.render(<Harness ws={split} />));
    const tab = host.querySelector<HTMLElement>('#tab-p-a1') as HTMLElement;
    const ring = tab.firstElementChild as HTMLElement;
    expect(ring.dataset.ring).toBe('needs-you');
    expect(ring.title).toBe('Needs you');
    expect(ring.querySelector('[data-state-words]')?.textContent).toBe('Needs you');
    expect(ring.querySelector('.kit-avatar')).not.toBeNull();
    expect(tab.querySelector('[data-pane-name]')?.textContent).toBe('claude · amber');
    // t-3963: the kind leaves with its " · " (app.css `.pane-name`), never as "c.. · amber"; the colour word is a part of its own.
    expect(tab.querySelector('[data-pane-name] .pane-name__front')?.textContent).toBe('claude · ');
    expect(tab.querySelector('[data-pane-name] .pane-name__last')?.textContent).toBe('amber');
    expect(tab.title).toBe('claude · amber');
    expect(tab.querySelector('.kit-mark')).toBeNull();
    // The bar is measured on its own (app.css `.pane-bar`). t-3977: split and maximize are in ⋯, not the bar; the bar's tools are the
    // agent's views (one segmented control, the one shown pressed) and ⋯.
    const bar = tab.closest('.pane-bar') as HTMLElement;
    expect(bar.querySelectorAll('[data-pane-tool]')).toHaveLength(0);
    // With no other view of the agent, there is nothing to switch between.
    expect(bar.querySelector('[data-pane-views]')).toBeNull();
    // t-4420: a pane without tabs has no bar; its head card keeps the avatar (its tooltip is the name) and the name.
    const solo = host.querySelector<HTMLElement>('[data-pane="p-solo"] [data-bar-folded]') as HTMLElement;
    expect(solo.querySelector('[title="codex · teal"] .kit-avatar')).not.toBeNull();
    expect(solo.querySelector('[data-pane-who-name]')?.textContent).toBe('codex · teal');
    expect(solo.closest('[data-pane]')?.querySelector('.agent-warnings [data-no-ask]')?.textContent).toContain('Runs without asking');
  });

  it('makes node-supplied pane labels visible', () => {
    const raw = 'clau\u3164de\u202e · teal\ue000';
    const hiddenFleet = [{ ...fleet[0]!, name: raw }];
    const one = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'tabs', active: 0, children: [{ type: 'pane', id: 'p-hidden', panel: 'agent', bind: { agent: hiddenFleet[0]!.id } }] } });
    act(() => root.render(<div style={{ position: 'relative', width: 600, height: 400 }}>
      <Workspace ws={one} dispatch={() => {}} fleet={hiddenFleet} bindings={{ attention: new Map() }} narrow={false}
        {...barePanels(hiddenFleet, (c) => <p>{c.agent?.name}</p>)} welcome={null} />
    </div>));
    const tab = host.querySelector<HTMLElement>('#tab-p-hidden')!;
    expect(tab.title).toBe('clau\\u{3164}de\\u{202e} · teal\\u{e000}');
    expect(tab.querySelector('[data-pane-name]')?.textContent).toBe('clau\\u{3164}de\\u{202e} · teal\\u{e000}');
  });

  it('verifies pane labels across format, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u200d', '\\u{200d}'], ['\u0085', '\\u{85}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      const raw = `co${char}dex · teal`;
      const hiddenFleet = [{ ...fleet[0]!, name: raw }];
      const one = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'tabs', active: 0, children: [{ type: 'pane', id: 'p-edge', panel: 'agent', bind: { agent: hiddenFleet[0]!.id } }] } });
      act(() => root.render(<div style={{ position: 'relative', width: 600, height: 400 }}>
        <Workspace ws={one} dispatch={() => {}} fleet={hiddenFleet} bindings={{ attention: new Map() }} narrow={false}
          {...barePanels(hiddenFleet, (c) => <p>{c.agent?.name}</p>)} welcome={null} />
      </div>));
      const tab = host.querySelector<HTMLElement>('#tab-p-edge')!;
      expect(tab.title).toBe(`co${escaped}dex · teal`);
      expect(tab.querySelector('[data-pane-name]')?.textContent).toBe(`co${escaped}dex · teal`);
    }
  });

  it('still moves between tabs with the arrow keys, Home and End', () => {
    act(() => root.render(<Harness ws={split} />));
    const first = host.querySelector<HTMLElement>('#tab-p-a1') as HTMLElement;
    expect(first.getAttribute('aria-selected')).toBe('true');
    key(first, 'ArrowRight');
    expect(host.querySelector('#tab-p-a2')?.getAttribute('aria-selected')).toBe('true');
    expect(document.activeElement?.id).toBe('tab-p-a2');
    key(host.querySelector('#tab-p-a2') as HTMLElement, 'Home');
    expect(host.querySelector('#tab-p-a1')?.getAttribute('aria-selected')).toBe('true');
  });
});

describe('file rows', () => {
  const files = { list: async (p: string) => (p === '' ? [{ name: 'src', isDir: true, size: 0 }, { name: 'a.md', isDir: false, size: 1 }, { name: 'b.md', isDir: false, size: 2 }] : []), read: async () => new Uint8Array() };
  it('move by keyboard and mark the chosen one by aria-selected (a tint), not a bar', async () => {
    act(() => root.render(<FileManager files={files} rootName="app" />));
    await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
    const rows = [...host.querySelectorAll<HTMLElement>('[role=row][data-path]')];
    expect(rows.length).toBe(3);
    for (const r of rows) expect(r.className).toContain('fm-row');
    act(() => rows[0]?.focus());
    key(rows[0] as HTMLElement, 'ArrowDown');
    expect((document.activeElement as HTMLElement).dataset.path).toBe('a.md');
    const tree = host.querySelector('[role=treeitem]') as HTMLElement;
    expect(tree.className).toContain('fm-row');
    expect(tree.getAttribute('aria-selected')).toBe('true');
    expect(host.innerHTML).not.toMatch(/inset_2px/);
  });
});

describe('no bar on one side (the stylesheet and the components)', () => {
  const src = join(__dirname, '..');
  const css = readStyles();
  const rule = (sel: string) => css.split('\n').filter((l) => l.trimStart().startsWith(sel)).join('\n');

  it('draws the row, tab, rail icon and file row in front as a tint or a ring, never an inset offset to one side', () => {
    for (const sel of [".ide-row[aria-current='true']", ".rail__btn[aria-selected='true']", ".fm-row[aria-selected='true']", '.fm-row:focus-visible']) {
      const r = rule(sel);
      expect(r, sel).not.toBe('');
      expect(r, sel).not.toMatch(/inset\s+-?\d+(\.\d+)?px\s+0\s/); // inset X 0 …: a bar on the start or end edge
    }
    expect(rule(".ide-row[aria-current='true']")).toContain('var(--tint-accent)');
    expect(rule('.fm-row:focus-visible')).toContain('inset 0 0 0 2px var(--accent)'); // a ring on all four sides
    // The only edge bars left are content conventions: the diff's 2 px line bar (visual-language.md §2) and the same bar on a failed tool
    // call's output in a chat log (ADR-0138 decision 3).
    const sideBars = css.split('\n').filter((l) => /inset\s+-?[1-9]\d*(\.\d+)?px\s+0\s+0/.test(l));
    expect(sideBars.every((l) => l.includes('.diff-bar-') || l.trimStart().startsWith('.tool-output-failed {'))).toBe(true);
  });

  it('has no inset start bar in any component', () => {
    const walk = (dir: string): string[] => readdirSync(dir).flatMap((f) => { const p = join(dir, f); return statSync(p).isDirectory() ? walk(p) : p.endsWith('.tsx') && !p.endsWith('.test.tsx') ? [p] : []; });
    const offenders = walk(src).filter((f) => /shadow-\[inset_-?\d+px_0/.test(readFileSync(f, 'utf8')));
    expect(offenders).toEqual([]);
  });

  it('folds a narrow pane by its own width and keeps the avatar when the name goes', () => {
    expect(css).toMatch(/\.pane-bar \{ container: pane-bar \/ inline-size; \}/);
    // t-4359: the views are the head card's; a narrow head keeps their icons, the words squeezed (still the buttons' names).
    expect(css).toMatch(/@container pane-head \(max-width: 42rem\) \{\s*\.pane-head__word \{ max-width: 0; overflow: hidden; \}/);
    // t-5501: Restart and Stop become icons before the view labels to give the agent name more room.
    expect(css).toMatch(/@container pane-head \(max-width: 48rem\) \{\s*\[data-pane-restart\] \.pane-head__word, \[data-pane-stop\] \.pane-head__word \{ max-width: 0; overflow: hidden; \}\s*\[data-pane-restart\], \[data-pane-stop\] \{ gap: 0; padding: 0 var\(--space-1\); \}/);
    expect(css).toMatch(/@container tab-strip \(max-width: 11rem\) \{[^}]*\{ min-width: auto; \}\s*\.ide-tab \[data-pane-name\] \{ @apply sr-only; \}/);
    expect(css).not.toMatch(/\[data-pane-name\] \{ display: none/); // hidden from sight only: it stays the tab's accessible name
  });

  it('shows model, effort (or kind) and a compact context bar on line two when not doing', () => {
    const customFleet: AgentTileModel[] = [
      { ...fleet[0]!, id: 'laptop/known', model: 'Opus 5.5', effort: 'high', session: { modes: [], currentMode: '', models: [], currentModel: '', contextTokens: 84_000, contextWindow: 200_000 } },
      { ...fleet[1]!, id: 'laptop/partial', model: 'Sonnet 4', effort: '', session: undefined },
      { ...fleet[1]!, id: 'laptop/unknown', kind: 'claude-code', model: '', effort: '', session: undefined },
    ];
    act(() => root.render(<Explorer by="machine" onBy={noop} spread={new Map()} fleet={customFleet} machines={machines} open={[]}
      projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
    const known = host.querySelector('[data-agent-row="laptop/known"]')!;
    expect(known.querySelector('[data-agent-model-line]')?.textContent).toContain('Opus 5.5');
    expect(known.querySelector('[data-agent-effort]')?.textContent).toBe('· high');
    const meter = known.querySelector('[role="meter"]');
    expect(meter?.getAttribute('aria-valuenow')).toBe('42');
    expect(meter?.getAttribute('title')).toBe('Context 84K of 200K (42%)');
    const partial = host.querySelector('[data-agent-row="laptop/partial"]')!;
    expect(partial.querySelector('[data-agent-model-line]')?.textContent).toBe('Sonnet 4');
    expect(partial.querySelector('[data-agent-effort]')).toBeNull();
    expect(partial.querySelector('[role="meter"]')).toBeNull();
    // t-6626: no session, no context box: line two holds the model line alone (an empty box was a second item on it).
    expect(partial.querySelector('[data-agent-context]')).toBeNull();
    expect(known.querySelector('[data-agent-context] [role="meter"]')).not.toBeNull();
    const unknown = host.querySelector('[data-agent-row="laptop/unknown"]')!;
    expect(unknown.querySelector('[data-agent-model-line]')?.textContent).toBe('Claude Code');
    expect(unknown.querySelector('[role="meter"]')).toBeNull();
    expect(unknown.querySelector('[data-agent-context]')).toBeNull();
  });
});
