// @vitest-environment jsdom
// Round 3 close audit, gap 9 (t-4362): in the agent list, "Agents on 2 machines have changes in this project…" took three lines under
// a project's head in a 288 px list. It is a mark in the head now, its words in the head's tooltip and for a screen reader, as the
// head's other counts (t-4238). Neutral, never the needs-you colour (ADR-0102).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import type { ProjectSpread } from '../net/fleet';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const noop = () => {};
const agent = (id: string, machine: string): AgentTileModel => ({ id: `${machine}/${id}`, name: id, kind: 'claude', accent: 'var(--agent-teal)', machine,
  machineId: machine, workspace: '/w/shop', project: 'shop', projectId: 'p-shop', preview: '', state: 'working' });
const machines = ['laptop', 'desk'].map((id) => ({ id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() })) as MachineModel[];

const render = (changing: number) => {
  const spread = new Map<string, ProjectSpread>([['p-shop', { machines: ['laptop', 'desk'], agents: 2, changing }]]);
  act(() => root.render(<Explorer embedded by="project" onBy={noop} spread={spread} fleet={[agent('a1', 'laptop'), agent('a2', 'desk')]} machines={machines}
    open={[]} current="" projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
};

describe('changes on several machines in the agent list', () => {
  it('is a mark in the project\'s head with its words in the tooltip, not a note under it', () => {
    render(2);
    expect(host.querySelector('[role=note]')).toBeNull();
    const head = host.querySelector<HTMLElement>('[data-group="p-shop"] [data-group-counts]');
    expect(head?.querySelector('[data-project-changing]')).not.toBeNull();
    expect(head?.title).toContain('Agents on 2 machines have changes in this project.');
    expect(head?.textContent).toContain('Agents on 2 machines have changes in this project.');
    expect(head?.innerHTML).not.toContain('needs-you');
  });

  it('shows no mark while fewer than two machines have changes', () => {
    render(1);
    expect(host.querySelector('[data-project-changing]')).toBeNull();
    expect(host.querySelector('[data-group-counts]')?.getAttribute('title')).not.toContain('have changes');
  });
});
