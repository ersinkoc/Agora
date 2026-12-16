// @vitest-environment jsdom
// ADR-0156 slice 2 (t-2155): what a project sees of its plan limits: the three lists in words, no percent; "Plan limits…" for anyone
// whose hub answers, read only for a person who is not the owner of the whole hub; and the words for a project that does not share.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { quotaViewOf, setQuotaViewAccess, type ProjectQuotaView, type QuotaViewAccess } from '../net/quotaView';
import { ProjectQuotaPanel, ProjectQuotaViewDialog } from './ProjectQuotaView';
import { ProjectMenu } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setQuotaViewAccess(undefined); document.body.replaceChildren(); });

const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
const NOW = 1_800_000_000_000;
const sample = () => quotaViewOf({
  share: true, nowMs: NOW,
  routes: [
    { route: 'team-max', kind: 'claude-code', grouped: true, state: 'fresh', level: 'critical', nodeId: 'laptop', window: 'five_hour', observedAtMs: NOW - 120_000, resetsAtMs: NOW + 3_600_000, ready: true },
    { route: 'solo', kind: 'claude-code', grouped: true, state: 'unknown', reason: 'never_observed' },
  ],
  notShared: ['desk'],
  allowed: [{ route: 'team-max', kind: 'claude-code', wouldStartOn: ['laptop', 'mini'] }, { route: 'solo', kind: 'claude-code' }],
  agents: [{ agentId: 'laptop/agent-1', nodeId: 'laptop', kind: 'claude-code', route: 'team-max', give: 'ok' }],
});

describe('a project\'s plan limits (ADR-0156 slice 2, t-2155)', () => {
  it('says the three lists in words, the reading each state came from, and never a percent', () => {
    act(() => root.render(<ProjectQuotaPanel view={sample()} />));
    const text = host.textContent ?? '';
    for (const word of [t('quota-view-routes'), t('quota-view-allowed'), t('quota-view-agents'), 'team-max', 'solo', 'laptop/agent-1',
      t('quota-view-state-critical'), t('quota-view-state-never'), t('quota-view-start-on', { machines: 'laptop, mini' }), t('quota-view-start-nowhere'),
      t('quota-view-agent-give'), t('quota-view-not-shared', { machines: 'desk', count: 1 })]) {
      expect(text, word).toContain(word);
    }
    expect(text).toContain('laptop');
    expect(text).not.toMatch(/\d+\s?%/);
    expect(host.querySelector('[data-quota-route="team-max"] .kit-tone-danger')).not.toBeNull();
  });

  it('is in the project menu for anyone whose hub answers, read only, and says when the project does not share', async () => {
    const row = { key: 'p1', name: 'Agora', agents: [], pinned: false, kept: true, folders: [] };
    const off: QuotaViewAccess = { view: vi.fn(async () => quotaViewOf({ share: false, nowMs: NOW })) };
    act(() => setQuotaViewAccess(off));
    act(() => root.render(<ProjectMenu row={row} onRemove={() => undefined} />));
    const menu = host.querySelector('button') as HTMLButtonElement;
    act(() => { menu.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); menu.click(); });
    const item = [...document.querySelectorAll('[role="menuitem"]')].find((e) => e.textContent?.includes(t('project-quota-menu'))) as HTMLElement;
    expect(item).toBeTruthy();
    act(() => item.click());
    await flush();
    const dialog = document.querySelector('[data-project-quota-view-dialog]') as HTMLElement;
    expect(dialog.textContent).toContain(t('quota-view-off'));
    expect(dialog.querySelector('[role="switch"]')).toBeNull();
    expect(off.view).toHaveBeenCalledWith('p1');
  });

  it('says so when the hub refuses', async () => {
    const refused: QuotaViewAccess = { view: vi.fn(async () => { throw { code: 'auth.forbidden' }; }) };
    act(() => root.render(<ProjectQuotaViewDialog access={refused} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(t('quota-view-failed'));
  });

  it('resets to loading immediately when projectId changes (F516991)', async () => {
    let resolveB!: (v: ProjectQuotaView) => void;
    const access: QuotaViewAccess = {
      view: vi.fn((projectId: string) => projectId === 'p1'
        ? Promise.resolve<ProjectQuotaView>({ share: true, now: 1000, routes: [{ route: 'route-alpha', kind: 'claude', window: '5h', state: 'fresh', level: 'ok', reason: '', ready: true, observedAt: 900, resetsAt: 2000, machine: 'm1', grouped: true }], allowed: [], agents: [], notShared: [] })
        : new Promise<ProjectQuotaView>((r) => { resolveB = r; })),
    };
    act(() => root.render(<ProjectQuotaViewDialog access={access} projectId="p1" name="P1" onClose={() => undefined} />));
    await flush();
    expect(document.body.textContent).toContain('route-alpha');

    act(() => root.render(<ProjectQuotaViewDialog access={access} projectId="p2" name="P2" onClose={() => undefined} />));
    expect(document.body.textContent).not.toContain('route-alpha');
    expect(document.querySelector('[role="status"]')?.textContent).toContain(t('quota-view-loading'));

    await act(async () => { resolveB({ share: true, now: 1000, routes: [{ route: 'route-beta', kind: 'claude', window: '5h', state: 'fresh', level: 'ok', reason: '', ready: true, observedAt: 900, resetsAt: 2000, machine: 'm1', grouped: true }], allowed: [], agents: [], notShared: [] }); });
    await flush();
    expect(document.body.textContent).toContain('route-beta');
  });
});
