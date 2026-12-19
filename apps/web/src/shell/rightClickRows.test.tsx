// @vitest-environment jsdom
// t-5511 slice 2: the window shell's rows answer a right click with their own ⋯'s items: a project row (Home, Board) its project menu, a
// machine row (Machines) the machine card's menu, a request row on Home its agent's menu, never Allow or Deny (t-11053: Home's list is the
// queue, its projects and machines are Projects' and Machines').
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { resetProjectList } from '../net/projectList';
import { ContextMenuHost, closeContextMenu, openContextMenuNow } from '../layout/ContextMenu';
import { PLACES } from './places';
import { AgentMenuContext } from '../components/agentMenu';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [],
  boards: demoBoards.map((b) => ({ ...b, shared: true })), projects: [], now: 0, link: 'live',
});
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); resetProjectList(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => { closeContextMenu(); root.unmount(); }); document.body.replaceChildren(); localStorage.clear(); resetProjectList(); });

const start = vi.fn();
const draw = (place: string, item?: string) => {
  const p = PLACES.find((x) => x.id === place);
  if (!p?.Second) throw new Error(`no ${place} place`);
  const Second = p.Second;
  const props: PlaceProps = {
    state: state(), sources: {}, actions: { start } as unknown as HostActions, nav: { place: place as PlaceProps['nav']['place'], item, go: vi.fn() },
    host: { workspace: () => null, panel: () => null, agentList: () => null },
  };
  act(() => root.render(<AgentMenuContext.Provider value={{ open: vi.fn() }}><ContextMenuHost /><aside className="shell-side"><Second {...props} /></aside></AgentMenuContext.Provider>));
};
const rightClick = (el: Element | null | undefined): boolean => {
  const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 10, clientY: 10 });
  act(() => { el?.dispatchEvent(e); });
  return e.defaultPrevented;
};
const labels = () => openContextMenuNow()?.items.map((x) => x.label);

describe('the shell\'s rows answer a right click with their own menu (t-5511)', () => {
  it('a project row on Board: the same items as its ⋯', () => {
    for (const place of ['board']) {
      draw(place, 'demo-login');
      const row = host.querySelector('aside [data-shell-project="demo-login"]');
      expect(rightClick(row?.querySelector('.kit-row'))).toBe(true);
      expect(openContextMenuNow()?.label).toBe(t('project-actions', { name: 'login-fix' }));
      expect(labels()).toContain(t('project-pin'));
      expect(labels()).toContain(t('project-remove'));
      act(() => closeContextMenu());
    }
  });

  it('a machine row on Machines: the machine card\'s menu, starting an agent there while it is online', () => {
    for (const place of ['machines']) {
      draw(place);
      const online = (demoMachines as MachineModel[]).find((m) => m.online);
      if (!online) throw new Error('no online demo machine');
      const row = [...host.querySelectorAll('aside .kit-row')].find((r) => r.textContent?.startsWith(online.name));
      expect(rightClick(row)).toBe(true);
      expect(openContextMenuNow()?.label).toBe(t('machine-more', { name: online.name }));
      expect(labels()?.[0]).toBe(t('machine-start-here'));
      expect(labels()).toContain(t('machine-copy-id'));
      act(() => openContextMenuNow()?.items[0]?.run?.());
      expect(start).toHaveBeenLastCalledWith(online.id);
      act(() => closeContextMenu());
    }
  });

  it('a request on Home: its agent\'s menu, with no Allow or Deny', () => {
    draw('home');
    const first = demoApprovals.find((x) => demoAgents.some((a) => a.id === x.agentId));
    const agent = demoAgents.find((a) => a.id === first?.agentId);
    if (!first || !agent) throw new Error('no demo request with an agent');
    const row = [...host.querySelectorAll('aside .kit-row')].find((r) => r.textContent?.includes(first.agentName || agent.name));
    expect(rightClick(row)).toBe(true);
    expect(openContextMenuNow()?.label).toBe(t('agent-actions', { name: agent.name }));
    expect(labels()?.some((x) => /^(Allow|Deny)/.test(x))).toBe(false);
  });
});
