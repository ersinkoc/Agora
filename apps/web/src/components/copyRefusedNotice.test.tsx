// @vitest-environment jsdom
// t-6414: a copy chosen from a pane's ⋯ that the browser refuses (the clipboard API and the copy command it falls back to) is said in
// the window's notice, with the text to select by hand, instead of being dropped; Close takes it away, and a copy that works says
// nothing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from './useAnswerGuard';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { reduce, workspaceOf, type Workspace as WorkspaceState } from '../layout/engine';
import type { PanelState } from '../layout/panels';
import { LAYOUT_VERSION } from '../layout/tree';
import { Workspace } from '../layout/Workspace';
import { copyRefused } from '../net/copyRefused';
import { CopyRefusedNotice } from './CopyRefusedNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

const agent: AgentTileModel = { id: 'laptop/agent-7', name: 'claude · amber', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' };
const state: PanelState = Object.freeze({ fleet: [agent], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
const none = () => {};
const actions: HostActions = Object.freeze({ openAgent: none, openFromHome: none, openTool: none, review: none, history: none, browse: none, showNeeds: none, showChanges: none, dismiss: none, answers: {} as AnswerGuard, chat: {} });
const start: WorkspaceState = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'changes', bind: { agent: agent.id } } });

let host: HTMLElement;
let root: Root;
let written: string[];
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  written = [];
});
afterEach(() => {
  act(() => root.unmount()); host.remove();
  document.body.querySelectorAll('[role=menu]').forEach((m) => m.remove());
  act(() => copyRefused.close());
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, 'execCommand');
});

// The browser: the clipboard API writes, or refuses; the copy command it falls back to (net/clipboard.ts) refuses as well.
const browser = (refuses: boolean) => {
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText: async (text: string) => { if (refuses) throw new DOMException('', 'NotAllowedError'); written.push(text); } } });
  Object.defineProperty(document, 'execCommand', { configurable: true, value: () => false });
};

const draw = () => {
  function Harness() {
    let cur = start;
    return <div style={{ position: 'relative', width: 800, height: 600 }}>
      <Workspace ws={cur} dispatch={(a) => { cur = reduce(cur, a); }} fleet={[agent]} bindings={{ attention: new Map() }} narrow={false}
        panels={BUILTIN_REGISTRY} state={state} sources={{}} actions={actions} terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={null} />
      <CopyRefusedNotice />
    </div>;
  }
  act(() => root.render(<Harness />));
};

const settle = async () => { for (let i = 0; i < 5; i++) await act(async () => { await Promise.resolve(); }); };
const choose = async (label: string) => {
  act(() => { (host.querySelector('[aria-label^="Pane options: "]') as HTMLButtonElement).click(); });
  const item = [...document.body.querySelectorAll<HTMLElement>('[role=menuitem]')].find((m) => m.textContent?.trim() === label);
  expect(item, label).toBeDefined();
  act(() => { item?.click(); });
  await settle();
};
const notice = () => document.querySelector<HTMLElement>('[data-copy-refused]');

it('says a refused Copy agent address in the notice, with the address to select, until Close', async () => {
  browser(true);
  draw();
  expect(notice()).toBeNull();
  await choose('Copy agent address');
  expect(notice()?.getAttribute('role')).toBe('status');
  expect(notice()?.textContent).toContain('Your browser did not allow copying. Select the text and copy it yourself.');
  expect(notice()?.querySelector('code')?.textContent).toBe('laptop/agent-7');
  // The focus is on the text, selected, so Ctrl+C copies it; Close is the next stop.
  expect(document.activeElement).toBe(notice()?.querySelector('code'));
  expect(document.getSelection()?.toString()).toBe('laptop/agent-7');
  act(() => { (notice()?.querySelector('button[aria-label="Close"]') as HTMLButtonElement).click(); });
  expect(notice()).toBeNull();
});

it('closes on Escape and gives the focus back to where it was', async () => {
  browser(true);
  draw();
  const menuButton = host.querySelector('[aria-label^="Pane options: "]') as HTMLButtonElement;
  await choose('Copy agent address');
  const code = notice()?.querySelector('code') as HTMLElement;
  expect(document.activeElement).toBe(code);
  act(() => { code.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  expect(notice()).toBeNull();
  expect(document.activeElement).toBe(menuButton);
});

it('says a refused Copy agent name the same way, and a new refusal replaces the old one', async () => {
  browser(true);
  draw();
  await choose('Copy agent address');
  await choose('Copy agent name');
  expect(document.querySelectorAll('[data-copy-refused]')).toHaveLength(1);
  expect(notice()?.querySelector('code')?.textContent).toBe('claude · amber');
});

it('says nothing when the copy works, and a copy that works closes an earlier refusal', async () => {
  browser(false);
  draw();
  await choose('Copy agent address');
  expect(written).toEqual(['laptop/agent-7']);
  expect(notice()).toBeNull();
  act(() => copyRefused.show('earlier'));
  await choose('Copy agent name');
  expect(written).toEqual(['laptop/agent-7', 'claude · amber']);
  expect(notice()).toBeNull();
});
