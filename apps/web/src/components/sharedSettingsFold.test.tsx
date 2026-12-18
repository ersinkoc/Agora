// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { SharedItem, SharedSource } from '../net/share';
import { SharedSettings } from './SharedSettings';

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

const item: SharedItem = {
  name: 'db-mcp',
  kind: 'mcp_server',
  mcp: { command: 'npx', args: [], env: [], url: '', headers: [] },
  hash: 'h',
  scope: { projectId: 'github.com/Org/Repo.git#1', kinds: [] },
  issuedMs: 1,
  signer: 'owner',
  signature: new Uint8Array([1]),
  refused: [],
};

it('resolves project label in SharedSettings when scope.projectId differs by case or .git suffix', async () => {
  const source: SharedSource = { list: async () => [item] } as unknown as SharedSource;
  await act(async () => {
    root.render(<SharedSettings source={source} machineName={(id) => id} canSign projects={[{ projectId: 'github.com/org/repo#1', label: 'my-repo' }]} kinds={[]} />);
  });
  expect(host.textContent).toContain('my-repo');
});
