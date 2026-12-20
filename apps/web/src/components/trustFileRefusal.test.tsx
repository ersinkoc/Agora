// @vitest-environment jsdom
// t-11979 (t-11955's follow-up): an owner-signed change refused by a machine that cannot read one of its trust files whole comes back as
// `device.trust_file_unreadable` {node_id, file}. The window's own switches do not know that code; they said only the action's general
// failure ("did not go through"). Now the shared error words say it, naming the machine and the file, and the codes they do know keep
// their own words.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError } from '../net/live';
import { setProjectQuotaAccess, type ProjectQuota, type ProjectQuotaAccess } from '../net/projectQuota';
import { PlanChips } from '../shell/places/usage/PlanChips';
import type { Plan } from '../shell/places/usage/plans';
import { DEMO_TEAM, fixedFlowSource } from '../flows/flowDemo';
import { SetupFlowDialog } from '../flows/SetupFlow';
import { ProjectQuotaDialog } from './ProjectQuota';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setProjectQuotaAccess(undefined); setLanguage('en'); document.body.replaceChildren(); });

const flush = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });
const unreadable = () => new CommandError('device.trust_file_unreadable', { node_id: 'laptop', file: 'device-revocations' });
const kept = (over: Partial<ProjectQuota> = {}): ProjectQuota => ({ share: true, routes: ['team-max'], signedBy: 'web-1', signedAt: 10, ...over });
const alertText = () => [...document.querySelectorAll('[role="alert"]')].map((a) => a.textContent ?? '').join(' | ');
// agent-272's read: the long sentence is a danger callout's body under the action's short title, not bold or all-red text.
const calloutSays = (title: string) => {
  const box = [...document.querySelectorAll('.kit-callout[role="alert"]')].find((c) => c.querySelector('.kit-callout__title')?.textContent === title);
  expect(box, title).toBeTruthy();
  expect(box?.querySelector('.kit-callout__body')?.textContent).toContain('device-revocations');
};
const namesTheFile = (text: string) => {
  expect(text).toContain('laptop');
  expect(text).toContain('device-revocations');
  expect(text).not.toContain('Try again');
};

describe('a refusal for a trust file the machine cannot read (t-11979)', () => {
  it('a project\'s plan limit settings say it when the save is refused', async () => {
    const access: ProjectQuotaAccess = { get: vi.fn(async () => kept({ share: false, routes: [] })), set: vi.fn(async () => { throw unreadable(); }) };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    act(() => (document.querySelector('[data-project-quota] [role="switch"]') as HTMLButtonElement).click());
    await act(async () => { [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === t('project-quota-save'))?.click(); });
    await flush();
    namesTheFile(alertText());
    calloutSays(t('project-quota-failed-title'));
  });

  it('a plan chip says it when its change is refused, and goes back', async () => {
    const plans: Plan[] = [{ key: 'group:claude-code:team-max', group: 'team-max', tool: 'claude-code', machines: [{ id: 'laptop', name: 'laptop', online: true, lastSeenMs: 1 }], windows: [], agents: [] }];
    setProjectQuotaAccess({ get: vi.fn(async () => kept()), set: vi.fn(async () => { throw unreadable(); }) });
    act(() => root.render(<PlanChips projectId="p-1" plans={plans} allowed={[]} />));
    await flush();
    const chip = () => [...host.querySelectorAll<HTMLButtonElement>('[role="checkbox"]')].find((b) => /team-max/.test(b.textContent ?? ''));
    act(() => chip()?.click());
    await flush();
    expect(chip()?.getAttribute('aria-checked')).toBe('true');
    namesTheFile(alertText());
  });

  it('starting a flow says it when the machine refuses it', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    const at = new Date(2026, 11, 11, 14, 0).getTime();
    const source = { ...fixedFlowSource('p', at), team: () => team, enable: vi.fn(async () => { throw unreadable(); }) };
    act(() => root.render(<SetupFlowDialog source={source} flowKey="p" current={source.flow('p')} onClose={() => {}} />));
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-flow-start]')!.click(); await new Promise((r) => setTimeout(r, 15)); });
    const go = () => document.querySelector<HTMLButtonElement>('[data-flow-sign-go]');
    for (let i = 0; i < 20 && go()?.disabled !== false; i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    await act(async () => { go()!.click(); });
    await flush();
    expect(source.enable).toHaveBeenCalledTimes(1);
    namesTheFile(alertText());
    calloutSays(t('flow-setup-failed-title'));
  });
});
