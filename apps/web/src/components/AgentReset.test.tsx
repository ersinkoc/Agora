import { beforeEach, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { QuotaObs } from '../net/quota';
import { AgentQuotaButton, QuotaProvider } from './Quota';

const now = Date.UTC(2026, 11, 30, 12);
const min = 60_000;
const agent: AgentTileModel = {
  id: 'm/a', name: 'codex · amber', kind: 'codex', accent: 'var(--accent)', machine: 'Laptop',
  machineId: 'm', workspace: '/w', project: 'w', state: 'working', preview: '',
};
const obs = (over: Partial<QuotaObs> = {}): QuotaObs => ({
  tool: 'codex', machineId: 'm', usedPercent: 70, observedAtMs: now, window: 'five_hour', resetsAtMs: now + 30 * min, ...over,
});
const draw = (list: QuotaObs[], stale = false, other: AgentTileModel[] = []) => renderToStaticMarkup(
  <QuotaProvider obs={list} machines={new Map()} fixedNow={now}>
    <AgentQuotaButton className="pane-head__limits" agent={agent} stale={stale} timeline={{ fleet: [agent, ...other], known: [] }} />
  </QuotaProvider>,
);

beforeEach(() => setLanguage('en'));

it('chooses the fullest fresh window of this machine and tool, even if another resets sooner', () => {
  const html = draw([obs(), obs({ machineId: 'elsewhere', usedPercent: 100 }), obs({ tool: 'claude', usedPercent: 99 }),
    obs({ usedPercent: 78, window: 'seven_day', resetsAtMs: now + 787 * min })]);
  expect(html).toContain('Seven days </span>78% · 13 h 7 min');
  expect(html).toContain('Resets in 13 h 7 min');
  expect(html).not.toContain('data-high');
});

it('breaks a tie by the nearer reset and warns from 80 percent', () => {
  const html = draw([obs({ usedPercent: 80, window: 'seven_day', resetsAtMs: now + 787 * min }), obs({ usedPercent: 80 })]);
  expect(html).toContain('Five hours </span>80% · 30 min');
  expect(html).toContain('data-high="true"');
});

it('keeps the original limits control without any countdown when the reading is unusable', () => {
  for (const html of [draw([]), draw([obs()], true), draw([obs({ observedAtMs: now - 301 * min })]),
    draw([obs({ resetsAtMs: now })]), draw([obs({ resetsAtMs: 0 })])]) {
    expect(html).toContain('pane-head__limits');
    expect(html).not.toContain('agent-reset');
    expect(html).not.toContain('Resets in');
  }
});

it('hides an unassigned reading across two live logins of the same tool on the same machine', () => {
  const other = { ...agent, id: 'm/b', account: 'second' };
  expect(draw([obs()], false, [other])).not.toContain('agent-reset');
  for (const change of [{ closed: true }, { machineId: 'n' }, { kind: 'claude' }, { account: '' }]) {
    expect(draw([obs()], false, [{ ...other, ...change }])).toContain('agent-reset');
  }
});
