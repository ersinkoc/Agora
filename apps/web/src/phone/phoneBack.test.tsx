// @vitest-environment jsdom
// F518532: an agent's files and its changes fill the phone's screen, so the phone's Back closes them and stays with the agent.
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { loadAddress, useBackCloses } from '../net/backCloses';
import { PhoneAgent } from './Phone';

function Window({ children }: { children: ReactNode }) { useBackCloses(true); return <>{children}</>; }

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
// What they hold is not looked at here, only that they are dialogs that Escape closes, as they are.
vi.mock('../components/FilesView', () => ({ FilesView: () => null }));
vi.mock('../components/ChangesView', () => ({ ChangesView: () => null }));

const agent = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '', filesChanged: 2 } as AgentTileModel;
const settled = () => act(() => new Promise<void>((done) => setTimeout(done, 30)));
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); host.id = 'root'; document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

it.each([['Files', () => t('console-files')], ['Changes', () => t('changes-files', { count: 2 })]])('closes %s and stays with the agent', async (_what, name) => {
  history.pushState(null, '', '#/agent/n1%2Fa');
  act(() => root.render(<Window><PhoneAgent agent={agent} agents={[agent]} approvals={[]} machines={[]} onResolve={() => true} link="live" onOpen={() => {}} onBack={() => {}}
    loadDiff={async () => ''} filesOf={() => ({ read: async () => new Uint8Array() }) as never} /></Window>));
  const button = [...host.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name());
  act(() => button!.click());
  await settled();
  expect(document.querySelector('[role=dialog]')).not.toBeNull();
  history.back();
  await settled();
  await settled();
  expect(document.querySelector('[role=dialog]')).toBeNull();
  expect(location.hash).toBe('#/agent/n1%2Fa');
});

// t-13343: a menu or dialog whose action loads another address closes with it. Chromium drops that load when a history step comes after it.
it('takes no history step once an action of what is open loads another address', async () => {
  const dialog = document.createElement('div');
  dialog.setAttribute('role', 'dialog');
  act(() => root.render(<Window>{null}</Window>));
  const back = vi.spyOn(history, 'back');
  const assign = vi.fn();
  const open = async () => { document.body.append(dialog); await settled(); expect(history.state?.agoraSheet).toBe(true); };
  await open();
  dialog.remove();
  loadAddress('/?safe=1', { location: { assign } } as unknown as Window);
  await settled();
  expect(assign).toHaveBeenCalledExactlyOnceWith('/?safe=1');
  expect(back).not.toHaveBeenCalled();
  // The window is still here after all: what the person opens and closes next takes its entry off again.
  await open();
  dialog.remove();
  await settled();
  expect(back).toHaveBeenCalledOnce();
  back.mockRestore();
});
