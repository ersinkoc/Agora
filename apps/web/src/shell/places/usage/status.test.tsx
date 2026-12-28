// @vitest-environment jsdom
// t-3845: the status bar names the plan nearest its limit, with its percentage and when that window resets, and "+N" for the others at
// 80 % or more; a click opens Usage with that plan chosen. Nothing is drawn while no plan is near its limit.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { QuotaProvider } from '../../../components/Quota';
import { demoAgents, demoMachines } from '../../../fixtures';
import { setLanguage, t } from '../../../i18n';
import type { HostActions } from '../../../layout/builtinPanels';
import type { PanelState } from '../../../layout/panels';
import type { QuotaObs } from '../../../net/quota';
import { resetShortText, resetsText } from '../../../net/quota';
import type { MachineModel } from '../../../net/view';
import type { PlaceProps } from '../../place';
import { statusPlan, usagePlace } from '.';
import type { Plan } from './plans';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = 1_800_000_000_000;
const MIN = 60_000;
let host: HTMLElement;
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
});

const state: PanelState = {
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [],
  now: NOW, link: 'live',
};
const obs = (machineId: string, window: string, usedPercent: number, resetsIn: number): QuotaObs =>
  ({ machineId, tool: 'codex', window, usedPercent, resetsAtMs: NOW + resetsIn, observedAtMs: NOW - 2 * MIN });
const draw = (o: readonly QuotaObs[], go = vi.fn()) => {
  const Status = usagePlace.Status;
  if (!Status) throw new Error('Usage has no status fact');
  const props: PlaceProps = { state, sources: {}, actions: {} as HostActions, nav: { place: 'home', go }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<QuotaProvider obs={o} machines={new Map()} fixedNow={NOW}><Status {...props} /></QuotaProvider>));
  return go;
};

describe('the status bar\'s plan', () => {
  it('names the fullest plan, its percentage and its reset, counts the others, and opens Usage on it', () => {
    const go = draw([obs('laptop', 'five_hour', 82, 95 * MIN), obs('build', 'five_hour', 97, 80 * MIN), obs('build', 'seven_day', 63, 5 * 86_400_000)]);
    const button = host.querySelector('button');
    // t-4479: the reset as Usage says it (t-4422), short; the long form ("Resets in 1 h 20 min (…)") in its tooltip.
    expect(button?.textContent).toBe(`${t('shell-status-plan', { name: 'Build server', percent: 97, when: resetShortText(NOW + 80 * MIN, NOW) })}+1`);
    expect(button?.hasAttribute('aria-label')).toBe(false);
    expect(button?.getAttribute('title')).toContain(resetsText(NOW + 80 * MIN, NOW));
    expect(button?.getAttribute('aria-description')).toContain(t('shell-plan-warnings', { count: 2 }));
    expect(button?.getAttribute('aria-description')).toContain('Five hours');
    act(() => button?.click());
    expect(go).toHaveBeenCalledWith('usage', 'plan:machine:codex:build');
  });
  it('says nothing while every plan is under 80 %, or the only one near it is on machines that are all offline', () => {
    draw([obs('laptop', 'five_hour', 79, 95 * MIN)]);
    expect(host.textContent).toBe('');
    draw([obs('gone', 'five_hour', 99, 95 * MIN)]);
    expect(host.textContent).toBe('');
  });
  it('picks the fullest plan and the window that is fullest in it', () => {
    const bar = (window: string, percent: number) => ({ key: window, machineId: 'm', machine: 'm', tool: 'codex', window, state: 'fresh' as const, percent, level: 'high' as const, resetsAtMs: 0, ageMs: 0 });
    const plan = (key: string, tightest: number | undefined, windows = [bar('five_hour', tightest ?? 0)]): Plan => ({ key, tool: 'codex', machines: [{ id: 'm', name: 'm', online: true, lastSeenMs: 0 }], windows, ...(tightest !== undefined ? { tightest } : {}), agents: [] });
    expect(statusPlan([plan('a', 81), plan('b', 40)])).toMatchObject({ plan: { key: 'a' }, more: 0 });
    expect(statusPlan([plan('a', 81), plan('b', 90, [bar('five_hour', 30), bar('seven_day', 90)])])).toMatchObject({ plan: { key: 'b' }, bar: { window: 'seven_day' }, more: 1 });
    expect(statusPlan([plan('a', undefined)])).toBeUndefined();
  });
});
