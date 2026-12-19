// The right sidebar's Usage tab (t-10475) is the Usage place's All plans page, as the phone's is (t-10263 S6): the plans, tokens by
// project, the fullest contexts and each machine's default login (ADR-0149). These carry over what the old Usage panel held to: no money,
// the context meter amber only from 80 %, every label shown as it is spelt, a plain empty state, and the usage figures themselves.
import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { ReactNode } from 'react';
import { setLanguage } from '../../../i18n';
import type { AgentTileModel } from '../../../model';
import { activeMs, hasUsage, usageView } from '../../../net/usageView';
import { loadRailTab, railItems } from '../../../components/rail';
import { QuotaProvider } from '../../../components/Quota';
import { DefaultLoginAccess } from '../../../components/DefaultLogins';
import { SideUsage } from './index';

const agent = (over: Partial<AgentTileModel>): AgentTileModel => ({ id: 'n1/a', name: 'claude · amber', accent: '#fff', machine: 'laptop', machineId: 'n1', workspace: '/w/app', project: 'app', projectId: 'p1', state: 'idle', preview: '', tokens: 0, ...over });
const fleet = [
  agent({ id: 'n1/a', tokens: 12_400, startedMs: 1_000, session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 50, contextWindow: 100, costMicros: 20_000, currency: 'USD' } }),
  agent({ id: 'n2/b', name: 'codex · plum', machine: 'vps', machineId: 'n2', tokens: 800, startedMs: 2_000, closed: true, endedMs: 62_000 }),
];
const at = (now: number, node: ReactNode) => renderToStaticMarkup(<QuotaProvider obs={[]} machines={new Map()} fixedNow={now}>{node}</QuotaProvider>);
const side = (list: readonly AgentTileModel[], now = 61_000) => at(now, <SideUsage fleet={list} machines={[]} />);

describe('the sidebar\'s Usage tab (no money)', () => {
  beforeEach(() => setLanguage('en'));
  it('adds tokens and time per machine and project, heaviest first', () => {
    const v = usageView(fleet, 61_000);
    expect(v.totalTokens).toBe(13_200);
    expect(v.byMachine.map((m) => m.machine)).toEqual(['laptop', 'vps']);
    expect(v.byProject[0]?.agents[0]?.contextPct).toBe(50);
    expect(activeMs(fleet[1] as AgentTileModel, 99_999_999)).toBe(60_000); // a closed agent stops at its end
    expect(activeMs(agent({}), 5)).toBeUndefined(); // a start this window did not see is unknown, not zero
    expect(activeMs(agent({ startedMs: 1_000 }), 6_000)).toBe(5_000);
  });
  it('shows the rail subject only when there is something to measure, and still reads the old saved name', () => {
    expect(hasUsage([agent({})])).toBe(false);
    expect(hasUsage(fleet)).toBe(true);
    expect(railItems({ needs: 0, changed: 0, messages: 0, hasUsage: true }).some((x) => x.id === 'usage')).toBe(true);
    expect(railItems({ needs: 0, changed: 0, messages: 0, hasUsage: false }).some((x) => x.id === 'usage')).toBe(false);
    expect(loadRailTab({ getItem: () => 'cost' })).toBe('usage');
  });
  it('draws All plans under the tab\'s own name, with no page title, and never a currency amount', () => {
    const html = side(fleet);
    expect(html).toContain('data-usage-all="side"');
    expect(html).toContain('class="shell-usage shell-usage--side"');
    expect(html).not.toContain('shell-main__title');
    expect(html).not.toMatch(/\$|USD|<details|reported by the agent/i);
    expect(html).toContain('Tokens by project');
    expect(html).not.toContain('kit-stat'); // the old panel's stat tiles are gone
  });
  it('keeps the context meter amber only from 80 % (the quota warning family), the accent below', () => {
    const ctx = (contextTokens: number) => side([agent({ tokens: 5, startedMs: 1, session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens, contextWindow: 100 } })], 5);
    expect(ctx(79)).not.toContain('shell-usage__fill--warn');
    expect(ctx(80)).toContain('shell-usage__fill--warn');
  });
  it('says plainly when no plan has reported yet, in the kit\'s empty state', () => {
    const html = side([agent({})], 1);
    expect(html).toContain('kit-empty');
    expect(html).toContain('No plan has reported yet');
  });
  it('shows each machine\'s default login where the window may read it (ADR-0149), and nothing where it may not', () => {
    const access = { inventory: JSON.stringify([{ id: 'n1', name: 'laptop', online: true, supported: true }]), read: () => new Promise<never>(() => {}) };
    const html = at(61_000, <DefaultLoginAccess.Provider value={access}><SideUsage fleet={fleet} machines={[]} /></DefaultLoginAccess.Provider>);
    expect(html).toContain('data-default-logins');
    expect(html).toContain('class="shell-usage__card"');
    expect(side(fleet)).not.toContain('data-default-logins');
  });
  it('shows project and agent labels as they are spelt, hidden characters made visible', () => {
    for (const [char, escaped] of [['\u3164', '\\u{3164}'], ['\u202e', '\\u{202e}'], ['\u061c', '\\u{61c}'], ['\u0001', '\\u{1}'], ['\u{f0000}', '\\u{f0000}'], ['\ue000', '\\u{e000}']] as const) {
      const html = side([agent({ name: `co${char}dex`, project: `pro${char}ject`, tokens: 5, startedMs: 1, session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 10, contextWindow: 100 } })], 5);
      expect(html).toContain(`co${escaped}dex`);
      expect(html).toContain(`pro${escaped}ject`);
    }
  });
});
