// @vitest-environment jsdom
// The row until 0.3.107, kept as the design Classic (t-15603); the list's views have agentViews.test.tsx.
// t-4238 (UI round 3, R3-1): the Agents list in the window shell. A project's name is never cut to two letters by its head's counts (they fold
// into one count whose words are its tooltip and its screen-reader text), an agent that needs you is listed once (in its group, with its
// ask), and a card's second line is one plain fact: what it asks or does, else its state and for how long. jsdom computes no layout, so
// this pins the markup; the widths are measured in Chromium (scripts/e2e-agents-list-fit.mjs).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { QuotaProvider } from './Quota';
import { Explorer } from './Explorer';
import { chooseListView } from '../net/listView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { chooseListView('design'); setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '' } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'claude-code · mint', kind: 'claude', accent: 'var(--agent-mint)', state: 'working', branch: 'main', filesChanged: 1, shared: true },
  { ...base, id: 'laptop/a2', name: 'codex · amber', kind: 'codex', accent: 'var(--agent-amber)', state: 'working', branch: 'cart', filesChanged: 3 },
  { ...base, id: 'laptop/a3', name: 'shell · teal', kind: 'shell', accent: 'var(--agent-teal)', state: 'idle', branch: 'main', since: Date.now() - 24_000 },
  { ...base, id: 'laptop/a4', name: 'claude-code · rose', kind: 'claude', accent: 'var(--agent-rose)', state: 'needs-you', branch: 'main' },
];
const machines: MachineModel[] = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 4, lastSeenMs: Date.now() }] as MachineModel[];
const spread = new Map([['id:webshop', { machines: ['Laptop', 'Build server'], agents: 4, changing: 0 }]]);
const noop = () => {};
const doingOf = (a: AgentTileModel) => a.id === 'laptop/a4' ? 'wants to run a command' : a.id === 'laptop/a2' ? 'Write the release notes' : undefined;
const render = (embedded: boolean, by: 'project' | 'machine' | 'kind' = 'project') => act(() => root.render(<Explorer embedded={embedded} by={by} onBy={noop}
  spread={spread} fleet={fleet} machines={machines} open={[]} projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop}
  onDismiss={noop} doingOf={doingOf} />));
const row = (id: string) => host.querySelector<HTMLElement>(`[data-agent-row="${id}"]`) as HTMLElement;
const lineTwo = (id: string) => row(id).querySelector('[data-agent-facts]') as HTMLElement;
// What a sighted person reads on line two: the text that is not for a screen reader only.
const seen = (el: Element) => [...el.querySelectorAll<HTMLElement>('*')].filter((e) => e.children.length === 0 && !e.closest('.sr-only') && !e.closest('[aria-hidden]') && !e.closest('.hidden'))
  .map((e) => e.textContent).filter(Boolean).join(' | ');

describe('the Agents place lists an agent that needs you once', () => {
  it.each(['classic', 'minimal'])('puts the plan warning below the %s card facts only when needed', selected => {
    localStorage.setItem('fleet.cardThemes.v1', JSON.stringify({ selected, custom: [] }));
    const now = Date.now();
    const obs = [{ machineId: 'laptop', tool: 'codex', window: 'five_hour', usedPercent: 96, observedAtMs: now, resetsAtMs: now + 60_000 }];
    act(() => root.render(<QuotaProvider obs={obs} machines={new Map()}>
      <Explorer embedded by="project" onBy={noop} spread={spread} fleet={fleet} machines={machines} open={[]} projects={[]}
        project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} doingOf={doingOf} />
    </QuotaProvider>));
    const lines = selected === 'classic' ? '[data-agent-lines]' : '.card-copy';
    expect(row('laptop/a2').querySelector(lines)?.lastElementChild?.getAttribute('data-level')).toBe('critical');
    expect(row('laptop/a1').querySelector('[data-level]')).toBeNull();
  });

  it('has no Needs you group above the projects in the window shell: the agent is in its project, its ask on its card', () => {
    render(true);
    expect(host.querySelector('[data-needs-you]')).toBeNull();
    expect(host.querySelectorAll('[data-agent-row="laptop/a4"]')).toHaveLength(1);
    expect(seen(lineTwo('laptop/a4'))).toBe('wants to run a command');
    // It comes first in its project, as the group above put it first.
    expect(host.querySelector('[data-group] [data-agent-row]')?.getAttribute('data-agent-row')).toBe('laptop/a4');
  });

  it('keeps the group in the old frame, which has no Needs you place', () => {
    render(false);
    expect(host.querySelectorAll('[data-needs-you] [data-agent-row]')).toHaveLength(1);
  });
});

describe("a group's head", () => {
  it('says its counts in words for a screen reader and the tooltip, and keeps a floor for its name', () => {
    render(true);
    const head = host.querySelector('[data-project-row]') as HTMLElement;
    const counts = head.querySelector('[data-group-counts]') as HTMLElement;
    const words = '4 agents · 1 needs you · 2 working · Same project · 2 machines. Open on Laptop, Build server';
    expect(counts.title).toBe(words);
    // The muted token falls below 4.5:1 on the current group’s tinted header in both themes.
    expect(counts.classList.contains('text-ink')).toBe(true);
    expect(counts.querySelector('.sr-only')?.textContent).toBe(words);
    // Unmeasured (jsdom draws no layout), all the counts show, each with its shape; the one count shows only once the head measured them
    // too wide beside the name's floor (scripts/e2e-agents-list-fit.mjs).
    const wide = counts.querySelector('[data-group-counts-wide]') as HTMLElement;
    expect(wide.className.split(' ')).toContain('flex');
    expect(wide.className).not.toContain('invisible');
    expect(counts.querySelector('[data-group-counts-one]')).toBeNull();
    // Open, its agents say who works: only what needs you has its mark, before how many there are. Folded, the head says both.
    expect([...wide.querySelectorAll('.kit-mark')].map((m) => m.parentElement?.lastChild?.textContent)).toEqual(['1']);
    expect(wide.lastElementChild?.textContent).toBe('4');
    act(() => head.click());
    expect([...head.querySelectorAll('[data-group-counts-wide] .kit-mark')].map((m) => m.parentElement?.lastChild?.textContent)).toEqual(['1', '2']);
    act(() => head.click());
    // The project's spread chip is one of the counts now, not beside them.
    expect(head.querySelectorAll('[role=img][aria-label^="Same project"]').length).toBe(1);
    expect(wide.querySelector('[aria-label^="Same project"]')).not.toBeNull();
    // The name keeps a floor of 12 characters (its own length when shorter).
    const name = head.querySelector('[data-group-name]') as HTMLElement;
    expect(name.style.minWidth).toBe('min(7ch, max(30%, 100% - 6.5rem))');
  });

  it('folds its counts into one, what needs you with its shape, when they and the name\'s floor do not both fit', () => {
    // A stand-in for layout: the head is `room` px wide and all the counts take 120 px; the name's floor is 7ch (56 px in jsdom).
    // The counts alone fit in 125 px: it is the name's floor that folds them, however its least width is written.
    let room = 125;
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth');
    const scroll = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollWidth');
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get() { return (this as HTMLElement).hasAttribute('data-project-row') ? room : 0; } });
    Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get() { return (this as HTMLElement).hasAttribute('data-group-counts-wide') ? 120 : 0; } });
    try {
      render(true);
      let counts = host.querySelector('[data-project-row] [data-group-counts]') as HTMLElement;
      expect(counts.dataset.folded).toBe('true');
      const one = counts.querySelector('[data-group-counts-one]') as HTMLElement;
      expect(one.lastChild?.textContent).toBe('1');
      expect(one.querySelector('.kit-mark')).not.toBeNull();
      expect(counts.querySelector('[data-group-counts-wide]')?.className).toContain('invisible');
      expect(counts.title).toContain('2 working'); // what folded away is still in its words
      act(() => root.unmount());
      root = createRoot(host);
      room = 177;
      render(true);
      counts = host.querySelector('[data-project-row] [data-group-counts]') as HTMLElement;
      expect(counts.dataset.folded).toBeUndefined();
      expect(counts.querySelector('[data-group-counts-one]')).toBeNull();
    } finally {
      if (width) Object.defineProperty(HTMLElement.prototype, 'clientWidth', width);
      if (scroll) Object.defineProperty(Element.prototype, 'scrollWidth', scroll);
    }
  });

  it("does not keep room for its + and ⋯ while they are hidden: they lie over the head's end on hover or focus", () => {
    render(true);
    const actions = host.querySelector('[data-project-row]')?.parentElement?.querySelector('[data-group-actions]') as HTMLElement;
    expect(actions.className).toContain('absolute');
    expect(actions.className).toContain('opacity-0');
    expect(actions.className).toContain('group-hover:opacity-100');
    expect(actions.className).toContain('focus-within:opacity-100');
    expect(actions.className).toContain('[@media(hover:none)]:static');
  });
});

describe("a card's second line is one plain fact", () => {
  it('shows model/kind on line two (while needs-you keeps its ask), moves doing, branch, machine, shared folder and ±N to the tooltip, and keeps state words for screen readers', () => {
    render(true);
    expect(seen(lineTwo('laptop/a3'))).toBe('Shell');
    expect(lineTwo('laptop/a3').querySelector('[data-agent-state-words]')?.textContent).toMatch(/^Idle · \d+ sec$/);
    expect(lineTwo('laptop/a3').querySelector('[data-agent-state-words]')?.className).toContain('sr-only');
    expect(seen(lineTwo('laptop/a2'))).toBe('Codex');
    expect(row('laptop/a2').title).toContain('Write the release notes');
    expect(lineTwo('laptop/a2').querySelector('[data-agent-state-words]')?.className).toContain('sr-only');
    expect(seen(lineTwo('laptop/a1'))).toBe('Claude');
    expect(lineTwo('laptop/a1').querySelector('[data-agent-state-words]')?.textContent).toBe('Working');
    for (const id of ['laptop/a1', 'laptop/a2', 'laptop/a3']) {
      const facts = lineTwo(id);
      for (const gone of ['[data-agent-branch]', '[data-agent-machine]', '[data-model-words]', '[data-shared-mark]', '[data-files-changed]']) expect(facts.querySelector(gone)).toBeNull();
    }
    const title = row('laptop/a1').title;
    for (const fact of ['Laptop', 'main', 'Shared', '1 file changed']) expect(title).toContain(fact);
    expect(row('laptop/a2').title).toContain('3 files changed');
  });
});
