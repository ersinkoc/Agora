// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { RepositoryOffice } from './RepositoryOffice';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

const makeProject = (id: string) => ({
  id,
  name: 'repo',
  buildings: [{
    id: 'node-1',
    name: 'Laptop',
    online: true,
    floors: [],
    needs: 0,
    working: 0,
    idle: 0,
    done: 0,
    error: 0,
  }],
}) as unknown as Parameters<typeof RepositoryOffice>[0]['projects'][number];

const makeAgent = (projectId: string): AgentTileModel => ({
  id: 'agent-1',
  nodeId: 'node-1',
  projectId,
  workspace: 'main',
  branch: 'main',
  workspaceRef: { node: 'node-1', id: 'ws-1' },
  git: true,
  closed: false,
} as unknown as AgentTileModel);

it('matches LocalHistory workspace agents when agent.projectId differs by case or .git suffix', () => {
  const project = makeProject('github.com/org/repo#1');

  act(() => root.render(
    <RepositoryOffice
      projects={[project]}
      project={project}
      fleet={[makeAgent('github.com/Org/Repo.git#1')]}
      live={true}
      loadHistory={async () => []}
      onProject={() => {}}
      onReport={() => {}}
      onInvestigated={() => {}}
      onBoard={() => {}}
    />,
  ));
  expect(host.querySelector('select[aria-label="Workspace"]')).toBeTruthy();
});
