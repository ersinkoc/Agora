// @vitest-environment jsdom
// t-10620 (the maintainer, 2026-12-18): the right sidebar's Projects tab follows the person's list (ADR-0157) and each row has the
// project's ⋯, so a project removed from the left list is not offered again and one can be removed here; its Team chat tab lists
// the messages the window holds, not the last five, under the composer.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { removeProject, resetProjectList } from '../net/projectList';
import { setTeamChatPostAccess, teamChatPostAccess } from '../net/teamChatPost';
import type { BoardModel, MessageModel } from '../net/view';
import type { AgentTileModel } from '../model';
import { Details, Inspector } from './Inspector';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); resetProjectList(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); setTeamChatPostAccess(undefined); localStorage.clear(); resetProjectList(); });

const board = (projectId: string, project: string): BoardModel => ({ projectId, project, folders: [{ nodeId: 'laptop', machine: 'Laptop', path: `~/src/${project}` }], tasks: [], leases: [] });
const none = { attention: [], approvals: [], changed: [], boards: [], messages: [], onOpen: () => {} };
const agent: AgentTileModel = { id: 'laptop/a', name: 'codex · teal', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'shop', project: 'shop', projectId: 'p-shop', state: 'working', preview: '' };
const msg = (i: number): MessageModel => ({ from: 'codex · teal', fromId: 'laptop/a', to: 'claude · amber', atMs: 1_000 + i, crossMachine: false, body: `Message ${i}` });

describe("the right sidebar's Projects tab", () => {
  it('leaves out a project removed from the list, and each row has its ⋯', () => {
    const boards = [board('p-shop', 'shop'), board('p-docs', 'docs')];
    act(() => root.render(<Details tab="board" {...none} fleet={[agent]} boards={boards} />));
    expect([...host.querySelectorAll('[data-side-project]')].map((r) => r.getAttribute('data-side-project'))).toEqual(['p-shop', 'p-docs']);
    expect(host.querySelector('[data-side-project="p-docs"] button[aria-label="Actions for docs"]')).not.toBeNull();
    act(() => removeProject('p-docs'));
    expect([...host.querySelectorAll('[data-side-project]')].map((r) => r.getAttribute('data-side-project'))).toEqual(['p-shop']);
  });

  it('says there is nothing when every project was removed', () => {
    act(() => removeProject('p-shop'));
    act(() => root.render(<Details tab="board" {...none} fleet={[agent]} boards={[board('p-shop', 'shop')]} />));
    expect(host.querySelector('[data-side-project]')).toBeNull();
    expect(host.textContent).toContain('No projects');
  });
});

describe("the right sidebar's Team chat tab", () => {
  it('lists the held messages under the composer, while the rail counts the recent ones', () => {
    act(() => setTeamChatPostAccess(teamChatPostAccess(async () => ({}))));
    const held = Array.from({ length: 12 }, (_, i) => msg(i)).reverse();
    act(() => root.render(<Inspector fleet={[agent]} {...none} messages={held.slice(0, 5)} heldMessages={held} projects={[]} onResolve={() => {}}
      open onOpenChange={() => {}} tab="messages" onTab={() => {}} />));
    const panel = host.querySelector('#inspector-panel')!;
    expect(panel.querySelectorAll('[aria-label="Team chat"] > li').length).toBe(12);
    const form = panel.querySelector('form.team-composer')!;
    const list = panel.querySelector('ul[aria-label="Team chat"]')!;
    expect(form.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(host.querySelector('#rail-messages')?.getAttribute('aria-label')).toContain('5');
  });
});
