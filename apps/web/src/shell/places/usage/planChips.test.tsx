// @vitest-environment jsdom
// "Plans it may use" saves at once (ADR-0156 slice 1): a press resends the kept sharing with the new routes sorted, never overwrites a
// newer change made elsewhere, and puts the chip back on a refusal. Without the owner's access the chips are read-only.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../../../i18n';
import { setProjectQuotaAccess, type ProjectQuota, type ProjectQuotaAccess } from '../../../net/projectQuota';
import type { Plan } from './plans';
import { PlanChips } from './PlanChips';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setProjectQuotaAccess(undefined); vi.restoreAllMocks(); });

const flush = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });
const plan = (over: Partial<Plan>): Plan => ({ key: 'k', tool: 'claude-code', machines: [{ id: 'laptop', name: 'laptop', online: true, lastSeenMs: 1 }], windows: [], agents: [], ...over });
const plans = [plan({ key: 'group:claude-code:team-max', group: 'team-max' }), plan({ key: 'machine:codex:laptop', tool: 'codex' })];
const kept = (routes: string[], signedAt = 10, share = true): ProjectQuota => ({ share, routes, signedBy: 'web-1', signedAt });
const chip = (name: RegExp) => [...host.querySelectorAll<HTMLButtonElement>('[role="checkbox"]')].find((b) => name.test(b.textContent ?? ''));
const draw = async () => { act(() => root.render(<PlanChips projectId="p-1" plans={plans} allowed={[]} />)); await flush(); };

describe('Plans it may use', () => {
  it('is read-only without the owner’s access', async () => {
    act(() => root.render(<PlanChips projectId="p-1" plans={plans} allowed={[{ route: 'team-max', kind: 'claude-code', startOn: [] }]} />));
    await flush();
    expect(host.querySelector('button')).toBeNull();
    expect(host.textContent).toContain('team-max');
  });

  it('resends the kept sharing with the routes sorted, each once', async () => {
    const set = vi.fn(async (_p: string, share: boolean, routes: readonly string[]) => kept([...routes], 11, share));
    const access: ProjectQuotaAccess = { get: vi.fn(async () => kept(['team-max'], 10, false)), set };
    setProjectQuotaAccess(access);
    await draw();
    expect(chip(/team-max/)?.getAttribute('aria-checked')).toBe('true');
    act(() => chip(/laptop/)?.click());
    await flush();
    expect(set).toHaveBeenCalledWith('p-1', false, ['laptop/codex', 'team-max']);
    expect(chip(/laptop/)?.getAttribute('aria-checked')).toBe('true');
  });

  it('saves nothing over a newer change made elsewhere, and shows what is in force', async () => {
    const get = vi.fn().mockResolvedValueOnce(kept(['team-max'], 10)).mockResolvedValueOnce(kept([], 12));
    const set = vi.fn();
    setProjectQuotaAccess({ get, set });
    await draw();
    act(() => chip(/laptop/)?.click());
    await flush();
    expect(set).not.toHaveBeenCalled();
    expect(chip(/team-max/)?.getAttribute('aria-checked')).toBe('false');
    expect(host.querySelector('[role="alert"]')?.textContent).toMatch(/changed somewhere else/);
  });

  it('puts the chip back when the hub refuses', async () => {
    setProjectQuotaAccess({ get: vi.fn(async () => kept(['team-max'])), set: vi.fn(async () => { throw { code: 'auth.forbidden' }; }) });
    await draw();
    act(() => chip(/team-max/)?.click());
    await flush();
    expect(chip(/team-max/)?.getAttribute('aria-checked')).toBe('true');
    expect(host.querySelector('[role="alert"]')?.textContent).toMatch(/Only the owner/);
  });

  it('starts one press for two clicks in the same tick', async () => {
    const set = vi.fn(async (_p: string, share: boolean, routes: readonly string[]) => kept([...routes], 11, share));
    setProjectQuotaAccess({ get: vi.fn(async () => kept(['team-max'])), set });
    await draw();
    act(() => { chip(/laptop/)?.click(); chip(/laptop/)?.click(); });
    await flush();
    expect(set).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="alert"]')).toBeNull();
  });

  it('starts clean on another project while a press is still on its way', async () => {
    const get = vi.fn(async (id: string) => (id === 'p-1' ? kept(['team-max']) : kept([], 20)));
    setProjectQuotaAccess({ get, set: vi.fn(() => new Promise<ProjectQuota>(() => { /* never answers */ })) });
    await draw();
    act(() => chip(/laptop/)?.click());
    await flush();
    expect(chip(/team-max/)?.disabled).toBe(true);
    act(() => root.render(<PlanChips projectId="p-2" plans={plans} allowed={[]} />));
    await flush();
    expect(get).toHaveBeenLastCalledWith('p-2');
    expect(chip(/team-max/)?.disabled).toBe(false);
    expect(chip(/team-max/)?.getAttribute('aria-checked')).toBe('false');
    expect(host.querySelector('[role="alert"]')).toBeNull();
  });

  it('says why when the settings cannot be read', async () => {
    setProjectQuotaAccess({ get: vi.fn(async () => { throw { code: 'auth.forbidden' }; }), set: vi.fn() });
    await draw();
    expect(host.querySelector('button')).toBeNull();
    expect(host.querySelector('[role="alert"]')?.textContent).toMatch(/Only the owner/);
  });
});
