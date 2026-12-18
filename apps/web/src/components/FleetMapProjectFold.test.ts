// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { FleetMap, openedProjectBoard } from './FleetMap';
import type { AgentTileModel } from '../model';
import type { BoardModel, MachineModel, ProjectLocation } from '../net/view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('FleetMap openedProjectBoard', () => {
  it('falls back to a team-only board with multiple writers when projectId differs by folded remote case', () => {
    const boards = [
      { projectId: 'github.com/Acme/Repo#root', teamOnly: true, writer: { id: 'n1', name: 'box', online: true } },
      { projectId: 'github.com/Acme/Repo#root', teamOnly: true, writer: { id: 'n2', name: 'srv', online: true } },
    ] as unknown as BoardModel[];
    expect(openedProjectBoard(boards, 'github.com/acme/repo#root')).toBe(boards[0]);
    expect(openedProjectBoard(boards, 'github.com/acme/other#root')).toBeUndefined();
  });

  it('matches locations and opened-project agents across folded remote case (F517108)', () => {
    const machines = [
      { id: 'n1', name: 'host-one', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1 },
      { id: 'n2', name: 'host-two', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1 },
    ] as MachineModel[];
    const fleet = [
      { id: 'n1/a1', name: 'agent-alpha', machineId: 'n1', machine: 'host-one', projectId: 'github.com/acme/repo#root', project: 'Repo', state: 'working', accent: '' },
      { id: 'n2/a2', name: 'agent-beta', machineId: 'n2', machine: 'host-two', projectId: 'github.com/acme/other#root', project: 'Other', state: 'working', accent: '' },
    ] as AgentTileModel[];
    const locations = [
      { node: 'n2', projectId: 'github.com/Acme/Repo#root', name: 'Repo', path: '/w', checkout: true },
      { node: 'n1', projectId: 'github.com/acme/other#root', name: 'Other', path: '/o', checkout: true },
    ] as unknown as ProjectLocation[];

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() => {
      root.render(createElement(FleetMap, { machines, fleet, messages: [], locations, onOpen: () => {} }));
    });

    const repoNode = host.querySelector('[data-map-project="github.com/Acme/Repo#root"]') as SVGElement | null;
    expect(repoNode?.getAttribute('aria-label')).toContain('host-one');
    expect(repoNode?.getAttribute('aria-label')).toContain('host-two');

    act(() => {
      repoNode?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    });
    expect(document.body.textContent).toContain('agent-alpha');

    act(() => root.unmount());
    host.remove();
  });
});
