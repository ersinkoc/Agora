// @vitest-environment jsdom
// ADR-0156 slice 2 (t-2155): a task's "Where it could go": asked only when the person asks, then the ready places best first, the ones
// not ready now and the ones left out, each with its reason in words; the holder and the paths it still holds; and the words for a
// project that does not share and for a task the hub does not have.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { adviceOf, adviceReasonKey, type QuotaViewAccess } from '../net/quotaView';
import { RouteAdviceSection } from './ProjectQuotaView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
const NOW = 1_800_000_000_000;
const button = (text: string) => [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement;
const plan = (state: string, level = '') => ({ route: 'team-max', kind: 'claude-code', grouped: true, state, level, ready: state === 'fresh' });

describe('where a task could go (ADR-0156 slice 2, t-2155)', () => {
  it('asks only when asked, then says the places best first with their reasons and the holder\'s leases', async () => {
    const advice = vi.fn(async () => adviceOf({
      share: true, nowMs: NOW,
      ranked: [{ agentId: 'laptop/agent-2', nodeId: 'laptop', kind: 'claude-code', route: 'solo', place: 'same_checkout', give: 'ok', plan: { ...plan('fresh', 'ok'), route: 'solo' } },
        { nodeId: 'vps', kind: 'codex', route: 'solo', place: 'other_machine', give: 'owner_start', plan: { ...plan('fresh', 'ok'), route: 'solo' } }],
      listed: [{ agentId: 'mini/agent-3', nodeId: 'mini', kind: 'claude-code', route: 'team-max', place: 'other_machine', give: 'ok', plan: plan('exhausted'), reason: 'same_group_exhausted' }],
      excluded: [{ agentId: 'desk/agent-4', nodeId: 'desk', kind: 'codex', route: 'desk/codex', give: 'ok', reason: 'route_not_allowed' }],
      holderAgentId: 'laptop/agent-1', holderPlan: plan('exhausted'), holderLeases: [{ path: 'src/a.rs', expiresAtMs: NOW + 600_000 }],
    }));
    const access: QuotaViewAccess = { view: vi.fn(), advice };
    act(() => root.render(<RouteAdviceSection access={access} projectId="p1" boardNode="laptop" taskId="t-1" />));
    expect(advice).not.toHaveBeenCalled();
    act(() => button(t('route-advice-show')).click());
    await flush();
    expect(advice).toHaveBeenCalledWith('p1', 'laptop', 't-1');
    const text = host.textContent ?? '';
    for (const word of [t('route-advice-ranked'), t('route-advice-listed'), t('route-advice-excluded'), 'laptop/agent-2',
      t('route-advice-start', { kind: 'codex', machine: 'vps' }), t('route-advice-place-checkout'), t('route-advice-why-same-group'),
      t('route-advice-why-not-allowed'), t('route-advice-holder', { agent: 'laptop/agent-1' }), 'src/a.rs', t('route-advice-read-only'),
      t('quota-view-state-exhausted')]) {
      expect(text, word).toContain(word);
    }
    expect(text).not.toMatch(/\d+\s?%/);
    expect([...host.querySelectorAll('[data-route-candidate]')].map((e) => e.querySelector('.font-medium')?.textContent))
      .toEqual(['laptop/agent-2', t('route-advice-start', { kind: 'codex', machine: 'vps' }), 'mini/agent-3', 'desk/agent-4']);
  });

  it('says when the project does not share, when the hub has no such task, and when it could not be read', async () => {
    const cases: [QuotaViewAccess['advice'], string][] = [
      [async () => adviceOf({ share: false, nowMs: NOW }), t('quota-view-off')],
      [async () => { throw { code: 'task.not_found' }; }, t('route-advice-missing')],
      [async () => { throw { code: 'node.offline' }; }, t('route-advice-failed')],
    ];
    for (const [advice, words] of cases) {
      act(() => root.render(<RouteAdviceSection key={words} access={{ view: vi.fn(), advice }} projectId="p1" boardNode="" taskId="t-1" />));
      act(() => button(t('route-advice-show')).click());
      await flush();
      expect(host.textContent, words).toContain(words);
    }
  });

  it('has words for every reason the hub gives', () => {
    for (const r of ['exhausted', 'same_group_exhausted', 'reset', 'unknown', 'not_shared', 'route_not_allowed', 'no_access', 'no_machine', 'later']) {
      expect(t(adviceReasonKey(r)), r).not.toBe(adviceReasonKey(r));
    }
  });

  it('resets and ignores stale advice responses when the task changes', async () => {
    let resolveFirst!: (v: ReturnType<typeof adviceOf>) => void;
    const first = new Promise<ReturnType<typeof adviceOf>>((res) => { resolveFirst = res; });
    const advice = vi.fn((_p: string, _b: string, taskId: string) =>
      taskId === 't-1' ? first : Promise.resolve(adviceOf({ share: true, nowMs: NOW, holderAgentId: 'laptop/agent-t2' })),
    );
    const access: QuotaViewAccess = { view: vi.fn(), advice };
    act(() => root.render(<RouteAdviceSection access={access} projectId="p1" boardNode="laptop" taskId="t-1" />));
    act(() => button(t('route-advice-show')).click());
    expect(host.textContent).toContain(t('route-advice-loading'));

    act(() => root.render(<RouteAdviceSection access={access} projectId="p1" boardNode="laptop" taskId="t-2" />));
    expect(button(t('route-advice-show'))).toBeTruthy();

    await act(async () => {
      resolveFirst(adviceOf({ share: true, nowMs: NOW, holderAgentId: 'laptop/agent-t1' }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.textContent).not.toContain('laptop/agent-t1');
    expect(button(t('route-advice-show'))).toBeTruthy();
  });
});
