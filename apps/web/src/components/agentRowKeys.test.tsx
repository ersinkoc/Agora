// @vitest-environment jsdom
// t-4157: an agent row's Rename and ⋯ are for the keyboard too. Tab goes row → Rename → ⋯ → the next row, and the two show while the
// row has keyboard focus (not only on hover or once one of them has it), and stay shown while the ⋯ menu is open.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { CloseAgentContext } from './CloseAgent';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const base = { machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', preview: '' } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'claude · amber', kind: 'claude', accent: 'var(--agent-amber)', state: 'working' },
  { ...base, id: 'laptop/a2', name: 'codex · teal', accent: 'var(--agent-teal)', state: 'idle' },
];
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now() }] as MachineModel[];
const noop = () => {};
const render = () => act(() => root.render(
  <CloseAgentContext.Provider value={async () => undefined}>
    <Explorer by="machine" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} projects={[]} project=""
      onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />
  </CloseAgentContext.Provider>));

// What Tab walks: buttons, fields and links in document order, minus those taken out of it.
const tabbable = () => [...host.querySelectorAll<HTMLElement>('button, input, a[href], [tabindex]')]
  .filter(el => !(el as HTMLButtonElement).disabled && el.tabIndex >= 0);
const actions = (id: string) => host.querySelector<HTMLElement>(`[data-agent-row="${id}"]`)?.parentElement?.querySelector<HTMLElement>('[data-agent-actions]');

describe("an agent row's actions from the keyboard", () => {
  it('Tab reaches the row, then its Rename, then its ⋯, then its More, then the next row', () => {
    render();
    const order = tabbable();
    const at = (el: Element | null | undefined) => order.indexOf(el as HTMLElement);
    const row1 = host.querySelector('[data-agent-row="laptop/a1"]');
    const rename1 = host.querySelector('[data-agent-rename="laptop/a1"]');
    const more1 = actions('laptop/a1')?.querySelector('button[aria-haspopup="menu"]');
    const more = host.querySelector('[data-agent-more="laptop/a1"]'); // t-11470: More joins the chip after ⋯; nothing before it moved
    const row2 = host.querySelector('[data-agent-row="laptop/a2"]');
    expect(more1?.getAttribute('aria-label')).toBe('Actions for claude · amber');
    expect([at(row1), at(rename1), at(more1), at(row2)].every(i => i >= 0)).toBe(true);
    expect(at(rename1)).toBe(at(row1) + 1);
    expect(at(more1)).toBe(at(rename1) + 1);
    expect(at(more)).toBe(at(more1) + 1);
    expect(at(row2)).toBe(at(more) + 1);
  });

  it('shows them while the row has keyboard focus and while the ⋯ menu is open', () => {
    render();
    const classes = actions('laptop/a1')?.className.split(/\s+/) ?? [];
    // Hidden until wanted, as before: hover, or focus inside them.
    expect(classes).toContain('opacity-0');
    expect(classes).toContain('group-hover:opacity-100');
    // The row's own keyboard focus shows them too (a click's focus does not), and an open ⋯ keeps them.
    expect(classes).toContain('group-has-[:focus-visible]:opacity-100');
    expect(classes).toContain('has-[[aria-expanded=true]]:opacity-100');
  });

  it('the docs say so', () => {
    const doc = readFileSync(join(__dirname, '../../../../docs/ux/main-window.md'), 'utf8');
    expect(doc).toContain('the pencil beside its row in the agent list (shown on hover or keyboard focus');
    expect(doc).toContain('in the **⋯** menu of its row in the agent list (shown on hover or keyboard focus');
  });

  it('Rename on the back leaves the name field with focus, not More', async () => {
    render();
    act(() => host.querySelector<HTMLButtonElement>('[data-agent-more="laptop/a1"]')?.click());
    const rename = [...host.querySelectorAll<HTMLButtonElement>('[data-agent-back] [data-back-action]')].find(b => b.textContent === 'Rename');
    expect(rename).toBeTruthy();
    act(() => rename?.click());
    await act(async () => { await new Promise(r => requestAnimationFrame(() => r(undefined))); });
    expect(document.activeElement?.closest('[data-agent-naming]')).toBeTruthy();
    expect(host.querySelector('[data-agent-back]')).toBeNull();
  });

  it('the back also holds what the hover ⋯ holds: this agent\'s card design, before Close agent', () => {
    render();
    act(() => host.querySelector<HTMLButtonElement>('[data-agent-more="laptop/a1"]')?.click());
    const labels = [...host.querySelectorAll('[data-agent-back] [data-back-action]')].map(b => b.textContent);
    expect(labels).toContain('Choose card design');
    expect(labels.at(-1)).toBe('Close agent');
  });
});
