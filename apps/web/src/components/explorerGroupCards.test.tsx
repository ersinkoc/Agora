// @vitest-environment jsdom
// t-5122 (the maintainer, 2026-12-09): the left list's groups ran together. Each group, in every grouping (machine, project, kind,
// state), and the Needs you, Other agents and Closed sections, is one card: a framed section whose first child is its title band, its
// rows in the card's body, no left guide line. jsdom draws nothing, so this pins the markup and the stylesheet's rules;
// scripts/screenshots-sidebar-groups.mjs measures and shows the real thing.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { removeProject, resetProjectList } from '../net/projectList';
import { Explorer } from './Explorer';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/shop', project: 'shop', projectId: 'id:shop', preview: '' } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'claude · amber', kind: 'claude', accent: 'var(--agent-amber)', state: 'needs-you' },
  { ...base, id: 'laptop/a2', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)', state: 'working' },
  { ...base, id: 'build/a3', name: 'codex · rose', kind: 'codex', accent: 'var(--agent-rose)', state: 'idle', machine: 'Build', machineId: 'build', workspace: '/w/api', project: 'api', projectId: 'id:api' },
  { ...base, id: 'laptop/a4', name: 'gemini · sky', kind: 'gemini', accent: 'var(--agent-sky)', state: 'finished', closed: true, endedMs: Date.now() - 60_000 },
];
const machines = [
  { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now() },
  { id: 'build', name: 'Build', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() },
] as MachineModel[];
const noop = () => {};
const render = (by: 'machine' | 'project' | 'kind' | 'state', embedded: boolean) => act(() => root.render(
  <Explorer by={by} onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} current="laptop/a2" projects={[]} project=""
    onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} embedded={embedded} />));

describe('the left list (t-5122)', () => {
  for (const embedded of [true, false]) {
    for (const by of ['machine', 'project', 'kind', 'state'] as const) {
      it(`grouped by ${by}${embedded ? ' in the window shell' : ' in the old frame'}: every group is a card with a title band and no guide line`, () => {
        render(by, embedded);
        const nav = host.querySelector('nav') as HTMLElement;
        const sections = [...nav.querySelectorAll('section')];
        expect(sections.length).toBeGreaterThan(1);
        for (const s of sections) {
          expect(s.classList.contains('ide-group'), s.outerHTML.slice(0, 120)).toBe(true);
          expect(s.firstElementChild?.classList.contains('ide-group__head'), s.outerHTML.slice(0, 120)).toBe(true);
        }
        // The Closed section is a card too, and each agent is inside a card's body.
        expect(sections.some((s) => s.getAttribute('aria-label') === 'Closed')).toBe(true);
        for (const row of nav.querySelectorAll('[data-agent-row]')) expect(row.closest('.ide-group__body'), row.id).not.toBeNull();
        expect(nav.querySelectorAll('.border-s').length).toBe(0);
      });
    }
  }

  it('the old frame\'s Needs you section is a card like the groups', () => {
    render('machine', false);
    const needs = host.querySelector('[data-needs-you]') as HTMLElement;
    expect(needs.classList.contains('ide-group')).toBe(true);
    expect(needs.firstElementChild?.classList.contains('ide-group__head')).toBe(true);
  });

  it('Other agents (a project the person took out of the list) is a card like the groups', () => {
    removeProject('id:api');
    try {
      render('project', true);
      const other = host.querySelector('[data-sidebar-other]') as HTMLElement;
      expect(other.classList.contains('ide-group')).toBe(true);
      expect(other.firstElementChild?.classList.contains('ide-group__head')).toBe(true);
      expect(other.querySelector('.ide-group__body [data-agent-row="build/a3"]')).not.toBeNull();
    } finally { act(() => { localStorage.clear(); resetProjectList(); }); }
  });

  it('a folded group is its title band alone', () => {
    render('kind', true);
    const head = host.querySelector('section[data-group] .ide-group__head button') as HTMLButtonElement;
    act(() => head.click());
    const card = head.closest('section') as HTMLElement;
    expect(card.children.length).toBe(1);
    expect(card.querySelector('.ide-group__body')).toBeNull();
  });

  it('the stylesheet draws the card on surface-1 with the theme\'s edge and the band on surface-2', () => {
    const css = readStyles();
    const rule = (sel: string) => css.match(new RegExp(`\\n\\s*${sel.replace(/[.]/g, '\\.')} \\{([^}]*)\\}`))?.[1] ?? '';
    // ADR-0024 Amendment D (N3a): the frame is `--edge`, transparent in Nightfall (colour, not lines) and the line in Classic and High contrast.
    expect(rule('.ide-group')).toMatch(/border border-edge bg-surface-1/);
    expect(rule('.ide-group__head')).toMatch(/bg-surface-2/);
    // The radius is written out: Tailwind also reads `rounded-s` as its logical-start utility (0.25rem on the start corners), which gave
    // the card a smaller radius on one side than its band, and let the list show through at the band's start corner.
    for (const sel of ['.ide-group', '.ide-card']) {
      expect(rule(sel)).toMatch(/border-radius: var\(--radius-s\)/);
      expect(rule(sel)).not.toMatch(/\brounded-s\b/);
    }
    // No coloured side bar on a card (the maintainer's earlier rule).
    expect(css).not.toMatch(/\.ide-group[^{]*\{[^}]*border-(inline-)?(s|start|left)/);
  });

  it('in the window shell a group is a titled block on the list, no box (S5, K3), framed with more contrast; the one in front in the accent', () => {
    const css = readFileSync(join(__dirname, '../shell/shell.css'), 'utf8');
    const rule = (sel: string) => css.match(new RegExp(`\\n${sel.replace(/[.[\]()'=>:-]/g, '\\$&')} \\{([^}]*)\\}`))?.[1] ?? '';
    // ADR-0024 Amendment B S5: no frame and the list's own surface, 12 px (space-3) before the next group so they never run together.
    expect(rule('.shell-side .ide-group')).toMatch(/background: var\(--group-bg\); border-color: transparent; margin-bottom: var\(--space-3\)/);
    expect(css).toMatch(/--group-bg: transparent;/);
    expect(css).toMatch(/@media \(prefers-contrast: more\) \{ \.shell-side \.ide-group \{ border-color: var\(--border\); \} \}/);
    expect(rule('.shell-side .ide-card')).toMatch(/background: var\(--row-bg\)/);
    expect(rule(".shell-side .ide-card[aria-current='true']")).toMatch(/background: var\(--row-current\)/);
    // The row in front is a tint, never a bar on its edge (visual-language.md, ListRow).
    expect(css).not.toMatch(/\.ide-card\[aria-current='true'\]::before/);
  });
});
