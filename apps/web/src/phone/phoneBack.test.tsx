// @vitest-environment jsdom
// F518532: an agent's files and its changes fill the phone's screen, so the phone's Back closes them and stays with the agent.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { PhoneAgent } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
vi.mock('../components/FilesDialog', () => ({ FilesDialog: () => <div data-files /> }));
vi.mock('../components/DiffDialog', () => ({ DiffDialog: () => <div data-diff /> }));

const agent = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '', filesChanged: 2 } as AgentTileModel;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

it.each([['data-files', () => t('console-files')], ['data-diff', () => t('changes-files', { count: 2 })]])('closes %s and stays with the agent', async (mark, name) => {
  history.pushState(null, '', '#/agent/n1%2Fa');
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} approvals={[]} machines={[]} onResolve={() => true} link="live" onOpen={() => {}} onBack={() => {}}
    loadDiff={async () => ''} filesOf={() => ({ read: async () => new Uint8Array() }) as never} />));
  const button = [...host.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name());
  act(() => button!.click());
  expect(document.querySelector(`[${mark}]`)).not.toBeNull();
  const popped = new Promise<void>((done) => { window.addEventListener('popstate', () => setTimeout(done, 0), { once: true }); });
  history.back();
  await act(() => popped);
  expect(document.querySelector(`[${mark}]`)).toBeNull();
  expect(location.hash).toBe('#/agent/n1%2Fa');
});
