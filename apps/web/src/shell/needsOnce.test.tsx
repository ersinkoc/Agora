// @vitest-environment jsdom
// t-5470 (UI round 9 finish, t-5392's shots): on the Needs you place the main area is what needs you, so nothing repeats it. The right
// sidebar leaves out its Needs you tab there (it opens on the next subject, the saved choice untouched), and with nothing waiting the
// place has no second area at all, instead of an empty column.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoStartApproval } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { Inspector } from '../components/Inspector';
import { AnswerHoldsProvider } from '../components/useAnswerGuard';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });

const quiet = demoAgents.map((a) => ({ ...a, state: a.state === 'needs-you' ? 'idle' as const : a.state }));
const shell = (approvals: PanelState['approvals'], side = true, onSide: (open: boolean) => void = () => {}) => {
  const state: PanelState = { fleet: quiet, machines: demoMachines as MachineModel[], approvals, attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' };
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'needs', item: undefined, go: () => {} }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<AnswerHoldsProvider listed={approvals.map((x) => x.id)}><Shell places={PLACES} props={props} start={null} end={null} side={side} onSide={onSide} /></AnswerHoldsProvider>));
};

describe('the Needs you place says what needs you once (t-5470)', () => {
  it('has no second area while nothing waits, and its list once a request comes', () => {
    shell([]);
    expect(host.querySelector('.shell-side')).toBeNull();
    expect(host.querySelector('main')?.className).toContain('shell-main--wide');
    shell([{ ...demoStartApproval, agentId: quiet[0]!.id }]);
    expect(host.querySelector('.shell-side')).not.toBeNull();
  });

  it('preserves a folded second area when visiting the empty place', () => {
    const onSide = vi.fn();
    const activePlace = () => host.querySelector<HTMLButtonElement>('.shell-place[aria-current="page"]')!;
    shell([], false, onSide);
    expect(activePlace().hasAttribute('aria-expanded')).toBe(false);
    act(() => activePlace().click());
    expect(onSide).not.toHaveBeenCalled();

    shell([{ ...demoStartApproval, agentId: quiet[0]!.id }], false, onSide);
    expect(host.querySelector('.shell-side')).toBeNull();
    expect(activePlace().getAttribute('aria-expanded')).toBe('false');
    act(() => activePlace().click());
    expect(onSide).toHaveBeenCalledExactlyOnceWith(true);
  });

  it('leaves the Needs you tab out of the right sidebar there, opening on the next subject without saving it', () => {
    const onTab = vi.fn();
    const draw = (without?: 'needs') => act(() => root.render(<Inspector tabs open attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]}
      onOpen={() => {}} onResolve={() => {}} onOpenChange={() => {}} tab="needs" onTab={onTab} {...(without ? { without } : {})} />));
    draw();
    expect(host.querySelector('#rail-needs')).not.toBeNull();
    draw('needs');
    expect(host.querySelector('#rail-needs')).toBeNull();
    expect(host.querySelector('#rail-changes')?.getAttribute('aria-selected')).toBe('true');
    expect(onTab).not.toHaveBeenCalled();
  });
});
