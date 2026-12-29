// @vitest-environment jsdom
// t-3729: an agent's right-click menu, the same on its row, its tile on Home and its pane's header.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { closeAsk } from '../net/closeAgent';
import { lastReplyAsk } from '../net/lastReply';
import { askAgentLook } from './AgentLookChoice';
import { ContextMenuHost, closeContextMenu } from '../layout/ContextMenu';
import { AgentMenuArea, AgentMenuContext, type AgentMenuActions, agentMenuItems, restartOf, useAgentMenuAt } from './agentMenu';
import { AgentTile } from './AgentTile';
import { CloseAgentContext } from './CloseAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'claude · amber', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '', ...over });
const labels = (items: { label: string }[]) => items.map((i) => i.label);

beforeEach(() => { setLanguage('en'); askAgentLook(); });
afterEach(() => askAgentLook());

describe('the items', () => {
  const all: AgentMenuActions = { open: vi.fn(), openInNewPane: vi.fn(), restart: vi.fn(), showBoard: vi.fn(), showMachine: vi.fn() };
  it('lists what the window can do, in order, and only that', () => {
    const items = agentMenuItems(agent(), { actions: all, canClose: true, lastReply: true, rename: vi.fn(), where: 'row' });
    expect(labels(items)).toEqual(['Open', 'Open in new pane', 'Rename', 'Choose character…', 'Copy last reply', 'Close agent', 'Show in Projects', 'Show machine: Laptop']);
    expect(items.find((i) => i.label === 'Close agent')?.hint).toBe('asks first');
    expect(labels(agentMenuItems(agent(), { actions: {}, canClose: false, lastReply: false, where: 'row' }))).toEqual(['Choose character…']);
    // Nothing before it: the first item never has a line above it.
    expect(agentMenuItems(agent(), { actions: { showBoard: vi.fn() }, canClose: false, lastReply: false, where: 'row' })[0]?.divider).not.toBe(true);
  });
  it('an agent that ended offers what its row offers, and no close or new pane', () => {
    const ended = agent({ closed: true, interrupted: { resumable: true, stillRunning: false } } as Partial<AgentTileModel>);
    expect(restartOf(ended)).toBe('resume');
    expect(labels(agentMenuItems(ended, { actions: all, canClose: true, lastReply: false, where: 'row' }))).toEqual(['Open', 'Choose character…', 'Resume', 'Show in Projects', 'Show machine: Laptop']);
    expect(restartOf(agent({ closed: true }))).toBeUndefined();
    expect(restartOf(agent({ closed: true, interrupted: { resumable: false, stillRunning: true } } as Partial<AgentTileModel>))).toBe('stop');
  });
  it('each item runs its action; Close agent asks first, as the ⋯ menu does', () => {
    const a = agent();
    const ask = vi.spyOn(closeAsk, 'ask');
    const reply = vi.spyOn(lastReplyAsk, 'ask');
    const items = agentMenuItems(a, { actions: all, canClose: true, lastReply: true, where: 'pane' });
    for (const i of items) i.run?.();
    expect(all.open).toHaveBeenCalledWith('n/a');
    expect(all.openInNewPane).toHaveBeenCalledWith('n/a');
    expect(all.showBoard).toHaveBeenCalled();
    expect(all.showMachine).toHaveBeenCalledWith(a);
    expect(ask).toHaveBeenCalledWith('n/a', 'pane');
    expect(reply).toHaveBeenCalledWith('n/a');
    closeAsk.cancel();
  });
});

describe('where it opens', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => closeContextMenu()); act(() => root.unmount()); host.remove(); });
  const rightClick = (el: Element) => act(() => { el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 9, clientY: 9 })); });
  const menuLabels = () => [...document.body.querySelectorAll('[role=menu] [role^=menuitem] .truncate')].map((e) => e.textContent);

  it('on a tile on Home and on a pane\'s header, with the window\'s actions', () => {
    const open = vi.fn();
    const actions: AgentMenuActions = { open, showBoard: vi.fn() };
    act(() => root.render(
      <CloseAgentContext.Provider value={async () => undefined}>
        <AgentMenuContext.Provider value={actions}>
          <AgentTile agent={agent()} context={{ group: 'machine' }} />
          <AgentMenuArea agent={agent()} where="pane" className="header">where</AgentMenuArea>
          <ContextMenuHost />
        </AgentMenuContext.Provider>
      </CloseAgentContext.Provider>));
    rightClick(host.querySelector('.tile') as Element);
    expect(document.body.querySelector('[role=menu]')?.getAttribute('aria-label')).toBe('Actions for claude · amber');
    expect(menuLabels()).toEqual(['Open', 'Choose character…', 'Close agent', 'Show in Projects']);
    // Where the agent is plain from the element, the menu names no one above its rows.
    expect(document.body.querySelector('[role=menu] [data-menu-heading]')).toBeNull();
    act(() => (document.body.querySelector('[role=menu] [role=menuitem]') as HTMLElement).click());
    expect(open).toHaveBeenCalledWith('n/a');
    rightClick(host.querySelector('.header') as Element);
    expect(menuLabels()).toEqual(['Open', 'Choose character…', 'Close agent', 'Show in Projects']);
  });

  // t-5511: the 3D Office's canvas draws no element per agent; a right click on an avatar opens the same menu at the pointer.
  it('at a point, for a part of the window with no element per agent (the 3D Office), with the same items', () => {
    const open = vi.fn();
    let at: ((x: number, y: number) => void) | undefined;
    function Canvas() {
      const menuAt = useAgentMenuAt('row');
      at = (x, y) => menuAt(agent(), x, y, null);
      return null;
    }
    act(() => root.render(
      <CloseAgentContext.Provider value={async () => undefined}>
        <AgentMenuContext.Provider value={{ open, showBoard: vi.fn() }}>
          <Canvas />
          <ContextMenuHost />
        </AgentMenuContext.Provider>
      </CloseAgentContext.Provider>));
    act(() => at?.(120, 80));
    expect(document.body.querySelector('[role=menu]')?.getAttribute('aria-label')).toBe('Actions for claude · amber');
    expect(menuLabels()).toEqual(['Open', 'Choose character…', 'Close agent', 'Show in Projects']);
    // Two agents may stand close together in the scene: the menu names whose it is, its state dot and name, above its first row.
    const heading = document.body.querySelector('[role=menu] [data-menu-heading]');
    expect(heading?.textContent).toBe('claude · amber');
    expect(heading?.querySelector('.state--working .state__mark')).not.toBeNull();
    expect(heading?.getAttribute('role')).toBe('presentation');
    act(() => (document.body.querySelector('[role=menu] [role=menuitem]') as HTMLElement).click());
    expect(open).toHaveBeenCalledWith('n/a');
  });
});
