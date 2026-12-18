// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { DirectoryInfo } from '../net/directory';
import type { MachineModel } from '../net/view';
import { StartAgent } from './StartAgent';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

it('does not treat inspected folder as another project in StartAgent when projectId differs by case or .git suffix', async () => {
  await act(async () => {
    root.render(
      <StartAgent
        projects={[{ node: 'n1', projectId: 'github.com/org/repo#1', label: 'laptop · repo', path: '/w' }]}
        machines={[{ id: 'n1', name: 'laptop', os: 'linux', online: true } as MachineModel]}
        loadKinds={async () => [{ kind: 'codex', name: 'Codex', installed: true }]}
        loadAccounts={async () => []}
        inspect={async (_node: string, path: string): Promise<DirectoryInfo> => ({
          path, projectId: 'github.com/Org/Repo.git#1', gitRoot: path, branch: 'main', portable: true,
        })}
        forTask={{ projectId: 'github.com/org/repo#1', project: 'repo', title: 'Fix bug' }}
        onStart={async () => undefined}
        onClose={() => {}}
      />,
    );
  });
  expect(document.body.querySelector('[role=alert]')).toBeNull();
  expect(document.body.textContent).toContain('Codex');
});
