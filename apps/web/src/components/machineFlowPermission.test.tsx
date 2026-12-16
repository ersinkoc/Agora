// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { FlowMachine } from '../flows/flowSource';
import { setLanguage } from '../i18n';
import { MachineFlowPermission } from './MachineFlow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

const mount = (machine: FlowMachine) => act(async () => {
  root.render(<MachineFlowPermission machine={machine} owner />);
});

it('puts the native control first and keeps terminal commands available when opening it fails', async () => {
  const invoke = vi.fn(async (_command: string, args: { open: boolean }) => !args.open);
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  await mount({ id: 'laptop', name: 'Laptop', online: true, choice: 'give' });

  const change = host.querySelector('button')!;
  expect(change.textContent).toBe('Change permission…');
  const terminal = host.querySelector('summary')!.parentElement as HTMLDetailsElement;
  expect(terminal.open).toBe(false);
  expect(terminal.querySelector('summary')?.textContent).toBe('Terminal commands');
  expect(terminal.querySelector('[aria-label="Copy agora node flow give_and_check"]')).not.toBeNull();
  expect(invoke.mock.calls).toEqual([['open_flow_settings', { machine: 'laptop', open: false }]]);

  await act(async () => change.click());
  expect(invoke).toHaveBeenLastCalledWith('open_flow_settings', { machine: 'laptop', open: true });
  expect(host.querySelector('[role="status"]')?.textContent).toContain('Couldn’t open the permission window.');
});

it('shows terminal commands directly and names a remote machine', async () => {
  const invoke = vi.fn(async () => false);
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  await mount({ id: 'build', name: 'Build server', online: true, choice: 'off' });

  expect(host.textContent).toContain('Run one of these commands in a terminal on Build server.');
  expect(host.textContent).not.toContain('Change permission…');
  const copy = host.querySelector('[aria-label="Copy agora node flow give"]')!;
  expect(copy.closest('details')).toBeNull();
  expect(invoke.mock.calls).toEqual([['open_flow_settings', { machine: 'build', open: false }]]);
});

it('ignores double-clicks on Change permission before re-render', async () => {
  let resolveOpen!: (ok: boolean) => void;
  let openCalls = 0;
  const invoke = vi.fn(async (_cmd: string, args: { open: boolean }) => {
    if (!args.open) return true;
    openCalls += 1;
    return new Promise<boolean>((r) => { resolveOpen = r; });
  });
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  await mount({ id: 'build', name: 'Build server', online: true, choice: 'off' });

  const btn = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('Change permission')) as HTMLButtonElement;
  await act(async () => {
    btn.click();
    btn.click();
  });
  expect(openCalls).toBe(1);
  expect(btn.disabled).toBe(true);

  await act(async () => { resolveOpen(true); });
  expect(btn.disabled).toBe(false);
});

it('resets local capability when switching machines before desktopFlow settles', async () => {
  let resolveRemote!: (ok: boolean) => void;
  const invoke = vi.fn((_cmd: string, args: { machine: string; open: boolean }) => {
    if (args.machine === 'laptop') return Promise.resolve(true);
    return new Promise<boolean>((r) => { resolveRemote = r; });
  });
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });

  await mount({ id: 'laptop', name: 'Laptop', online: true, choice: 'give' });
  const hasChange = () => [...host.querySelectorAll('button')].some((b) => b.textContent?.includes('Change permission'));
  expect(hasChange()).toBe(true);

  await mount({ id: 'remote', name: 'Remote', online: true, choice: 'off' });
  expect(hasChange()).toBe(false);

  await act(async () => { resolveRemote(false); });
  expect(hasChange()).toBe(false);
});
