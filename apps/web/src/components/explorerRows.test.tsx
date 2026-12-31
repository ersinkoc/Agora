// @vitest-environment jsdom
// The row until 0.3.107, kept as the design Classic (t-15603); the list's views have agentViews.test.tsx.
// #945: in the Agents list a helper row kept only "." of its name at 125 %: the name shared one truncating box with "started by …" and gave
// way to the badges, which never shrank. jsdom has no layout, so this pins the markup the fix relies on; scripts/e2e-helper-rows.mjs
// measures the real rows in Chromium.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { GroupBy } from '../net/fleet';
import { saveCards } from './cardLayouts';
import { Explorer } from './Explorer';
import { chooseListView } from '../net/listView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { chooseListView('design'); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const base = { machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '', accent: 'var(--agent-amber)', shared: true, skipsPermissions: true } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'rm-acp · amber' },
  { ...base, id: 'laptop/a2', name: 'rm-helper · teal', parentId: 'laptop/a1', parentName: 'rm-acp · amber' },
  { ...base, id: 'laptop/a3', name: 'rm-helper · sky', parentId: 'laptop/a2', parentName: 'rm-helper · teal' },
];

describe('an Agents-list row (#945)', () => {
  it('keeps the name in its own element, ahead of "started by", with a floor of the row', () => {
    act(() => root.render(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={fleet} machines={[]} open={[]} projects={[]} project="" onProject={() => {}} onToggle={() => {}} onCollapse={() => {}} onDismiss={() => {}} />));
    const rows = [...host.querySelectorAll<HTMLElement>('[data-agent-row]')];
    expect(rows).toHaveLength(3);
    for (const [i, row] of rows.entries()) {
      const a = fleet[i] as AgentTileModel;
      expect(row.classList.contains('@container')).toBe(true);
      const cell = row.querySelector('[data-agent-name-cell]') as HTMLElement;
      // A two-line card (the maintainer, 2026-12-03): the name has line one to itself, the facts are line two.
      expect(cell.parentElement?.hasAttribute('data-agent-lines')).toBe(true);
      expect(cell.nextElementSibling?.hasAttribute('data-agent-facts')).toBe(true);
      const name = cell.querySelector('[data-agent-name]') as HTMLElement;
      expect(name.textContent).toBe(a.name);
      // "started by …" gives way first (its room is only what is left over, `flex-1` from nothing), then the name, never its number (t-2346).
      expect(name.className).toContain('shrink');
      expect(name.className).not.toContain('flex-none');
      const note = cell.querySelector('.ms-1\\.5.hidden')?.parentElement;
      if (a.parentName) expect(note?.className).toContain('flex-1');
      expect(name.className).toContain('truncate');
      expect(row.title.startsWith(a.name)).toBe(true); // the full name when it is cut
      expect(row.title).toContain('Shared');
      if (a.parentName) expect(cell.textContent).toContain(`started by ${a.parentName}`);
      // An agent that acts without asking is one sign, a red bolt, never words; its meaning is its name, its tooltip and the row's title.
      // Each line of the card stays one line and is cut at its end (never wraps); the shared folder is in the card's tooltip only (t-4238).
      expect(row.className).toContain('flex-nowrap');
      expect(row.className).not.toContain('flex-wrap');
      expect(row.querySelector('[data-shared-mark]')).toBeNull();
      const badge = row.querySelector('[data-no-ask]') as HTMLElement;
      expect(badge.getAttribute('role')).toBe('img');
      expect(badge.getAttribute('aria-label')).toMatch(/^Runs without asking: /);
      expect(badge.textContent).toBe('');
      expect(badge.className).toContain('text-risk');
      expect(badge.className).toContain('flex-none');
      expect(badge.hasAttribute('tabindex')).toBe(false); // inside the row's button, which stays the one stop
      expect(row.title).toContain('Runs without asking');
    }
  });
});

// t-12193: the hover tools (Rename, Close, ⋯) lie over the card's end, where its acts-without-asking sign is; they draw that same sign first
// so it never disappears while the pointer is on the card (threat model T15). scripts/e2e-helper-rows.mjs hovers it in Chromium.
describe("the hover tools keep an agent's acts-without-asking sign (t-12193)", () => {
  const draw = (agents: AgentTileModel[]) => act(() => root.render(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={agents} machines={[]} open={[]} projects={[]} project="" onProject={() => {}} onToggle={() => {}} onCollapse={() => {}} onDismiss={() => {}} />));
  it('draws the same sign first in the tools: a picture, hidden from the accessibility tree, never a Tab stop', () => {
    draw(fleet.slice(0, 1));
    const tools = host.querySelector('[data-agent-actions]') as HTMLElement;
    const copy = tools.firstElementChild as HTMLElement;
    expect(copy.hasAttribute('data-no-ask-copy')).toBe(true);
    expect(copy.getAttribute('aria-hidden')).toBe('true');
    const sign = copy.querySelector('[data-no-ask]') as HTMLElement;
    const own = host.querySelector('[data-agent-row] [data-no-ask]') as HTMLElement;
    // One source: the very same sign as the card's own, the same glyph, colour and name for its tooltip.
    expect(sign.outerHTML).toBe(own.outerHTML);
    expect(copy.querySelector('[tabindex], button, a[href]')).toBeNull();
    expect(copy.hasAttribute('tabindex')).toBe(false);
    // Only where the tools lie over the card: with room of their own (a touch screen) the card's sign is not covered.
    expect(copy.className).toContain('[@media(hover:none)]:hidden');
  });
  // t-12780: Classic and cards keep the same sign in the row and its hover tools throughout a session switch.
  it.each(['classic', 'spine'])('copies the row\'s own sign exactly on the %s face, started so, switched so or asking', async (selected) => {
    const session = { modes: [{ id: 'default', name: 'Default', description: '' }, { id: 'yolo', name: 'Bypass', description: '', skipsPermissions: true }], models: [], currentMode: 'yolo' };
    const agents = [
      { ...fleet[0], id: 'laptop/s1', name: 'started so' },
      { ...fleet[0], id: 'laptop/s2', name: 'switched so', skipsPermissions: false, session },
      { ...fleet[0], id: 'laptop/s3', name: 'asking', skipsPermissions: false },
      { ...fleet[0], id: 'laptop/s4', name: 'started and switched', session },
    ] as AgentTileModel[];
    await act(async () => { await saveCards({ selected: 'classic', custom: [] }, { selected, custom: [] }, new Set()); });
    try {
      for (const currentMode of ['default', 'yolo', 'default']) {
        draw(agents.map((a) => a.session ? { ...a, session: { ...a.session, currentMode } } : a));
        for (const a of agents) {
          const row = host.querySelector(`[data-agent-row="${a.id}"]`) as HTMLElement;
          const expected = a.skipsPermissions ? 'started' : a.session && currentMode === 'yolo' ? 'session' : undefined;
          const signs = row.querySelectorAll('[data-no-ask]');
          expect(signs, a.name).toHaveLength(expected ? 1 : 0);
          expect(signs[0]?.getAttribute('data-no-ask') ?? undefined).toBe(expected);
          expect(row.title.includes('Runs without asking')).toBe(!!expected);
          const copy = row.parentElement?.querySelector('[data-no-ask-copy]') as HTMLElement;
          expect(copy.innerHTML).toBe(signs[0]?.outerHTML ?? '');
        }
      }
    } finally {
      await act(async () => { await saveCards({ selected, custom: [] }, { selected: 'classic', custom: [] }, new Set()); });
    }
  });
  it('draws nothing in the tools for an agent that asks', () => {
    draw([{ ...fleet[0], skipsPermissions: false } as AgentTileModel]);
    expect(host.querySelector('[data-agent-row] [data-no-ask]')).toBeNull();
    const copy = host.querySelector('[data-no-ask-copy]') as HTMLElement;
    expect(copy.childElementCount).toBe(0);
    expect(copy.className).toContain('empty:hidden');
  });
  it('the phone hides it: there the tools sit beside the card, keeping only ⋯', () => {
    // A string match on phone.css's rule (line 125 there), kept as the cheap tripwire: the copy is not [data-agent-more], so this rule hides it
    // on the phone, where only ⋯ shows beside the card. A reformatted rule fails here first; e2e-phone-frame covers the real phone.
    const css = readFileSync(join(__dirname, '../phone/phone.css'), 'utf8');
    expect(css).toContain('.phone-agents [data-agent-actions] > :not([data-agent-more]) { display: none; }');
  });
});

describe('large agent lists', () => {
  it('mounts nearby rows and retains a focused row as its chunk leaves the viewport', () => {
    type Visibility = (entries: { target: Element; isIntersecting: boolean }[]) => void;
    const observations = new Map<Element, Visibility>();
    vi.stubGlobal('IntersectionObserver', class {
      constructor(private readonly callback: Visibility) {}
      observe(element: Element) { observations.set(element, this.callback); }
      disconnect() {
        for (const [element, callback] of observations) {
          if (callback === this.callback) observations.delete(element);
        }
      }
    });
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
    vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => { f(0); return 0; }); // the next frame comes at once

    try {
      const many = Array.from({ length: 500 }, (_, i) => ({ ...base, id: `laptop/a-${i}`, name: `Agent ${i}` }));
      const render = (current?: string, items = many) => act(() => root.render(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={items}
        machines={[]} open={[]} current={current} projects={[]} project="" onProject={() => {}} onToggle={() => {}}
        onCollapse={() => {}} onDismiss={() => {}} />));
      const rows = () => host.querySelectorAll<HTMLButtonElement>('[data-agent-row]');
      render();
      expect(host.querySelectorAll('[data-machine-id]')).toHaveLength(1);
      expect(rows().length).toBe(0);

      const [first, second] = [...observations.keys()];
      expect(first).toBeDefined();
      expect(second).toBeDefined();
      const show = (target: Element | undefined, isIntersecting: boolean) => {
        if (target) act(() => observations.get(target)?.([{ target, isIntersecting }]));
      };
      show(first, true);
      const row = rows()[0] as HTMLButtonElement;
      expect(row.dataset.agentRow).toBe('laptop/a-0');
      expect(rows().length).toBeLessThan(50);

      act(() => row.focus());
      show(first, false);
      expect(document.activeElement).toBe(row);
      expect(row.isConnected).toBe(true);

      act(() => row.blur());
      expect(row.isConnected).toBe(false);
      show(second, true);
      expect(rows().length).toBeGreaterThan(0);
      expect(rows().length).toBeLessThan(50);

      const crossing = host.querySelector<HTMLButtonElement>('[data-agent-row="laptop/a-12"]')!;
      act(() => crossing.focus());
      show(second, false);
      render(undefined, many.slice(1));
      expect(document.activeElement).toBe(crossing);
      expect(crossing.closest('li')?.getAttribute('aria-posinset')).toBe('12');
      expect(crossing.closest('li')?.getAttribute('aria-setsize')).toBe('499');

      render('laptop/a-499', many.slice(1));
      expect(host.querySelector('[data-agent-row="laptop/a-499"]')?.getAttribute('aria-current')).toBe('true');
    } finally {
      vi.unstubAllGlobals();
    }
  });
});


const agents = (count: number) => Array.from({ length: count }, (_, i) => ({
  ...base, id: `laptop/b-${i}`, name: `Agent ${i}`, projectId: 'p1',
}));

function renderExplorer(items: AgentTileModel[], by: GroupBy = 'machine', current?: string) {
  act(() => root.render(<Explorer by={by} onBy={() => {}} spread={new Map()} fleet={items}
    machines={[]} open={[]} current={current} projects={[]} project="" onProject={() => {}} onToggle={() => {}}
    onCollapse={() => {}} onDismiss={() => {}} />));
}

it('keeps focus and a single accessible list after removing an earlier row', () => {
  const items = agents(20);
  renderExplorer(items);
  const button = host.querySelector<HTMLButtonElement>('[data-agent-row="laptop/b-5"]')!;
  act(() => button.focus());
  expect(document.activeElement).toBe(button);

  renderExplorer(items.slice(1));
  expect(document.activeElement).toBe(button);
  expect(host.querySelectorAll('nav ul')).toHaveLength(1);
  expect(button.closest('li')?.getAttribute('aria-posinset')).toBe('5');
  expect(button.closest('li')?.getAttribute('aria-setsize')).toBe('19');
});

it.each(['project', 'state'] as const)('keeps accessible %s groups while windowing rows', by => {
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  try {
    const items = agents(120).map((item, index) => index < 60 ? item : {
      ...item, projectId: 'p2', project: 'Other project', state: 'idle' as const,
    });
    renderExplorer(items, by, 'laptop/b-59');
    const groups = [...host.querySelectorAll('nav section[data-group]')];
    expect(groups).toHaveLength(2);
    expect(groups.map(group => group.getAttribute('data-group')).sort()).toEqual(by === 'project' ? ['p1', 'p2'] : ['idle', 'working']);
    for (const group of groups) expect(group.querySelectorAll('ul')).toHaveLength(1);
    const row = host.querySelector('[data-agent-row="laptop/b-59"]')?.closest('li');
    expect(row?.getAttribute('aria-posinset')).toBe('60');
    expect(row?.getAttribute('aria-setsize')).toBe('60');
    expect(host.querySelectorAll('[data-agent-row]')).toHaveLength(12);
  } finally {
    vi.unstubAllGlobals();
  }
});
