import { beforeEach, describe, expect, it } from 'vitest';
import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { QuotaBar, QuotaObs } from '../net/quota';
import { AgentQuotaDetails, GuestContext, LimitChip, QuotaProvider, QuotaSection, StartLimitHint } from './Quota';
import { QuotaRings } from './QuotaRings';
import { PhoneUsage, ResetButton, SideUsage } from '../shell/places/usage';

const agent = (over: Partial<AgentTileModel>): AgentTileModel => ({ id: 'n1/a', name: 'codex · amber', kind: 'codex', accent: '#fff', machine: 'Laptop', machineId: 'n1', workspace: '/w', project: 'w', state: 'idle', preview: '', ...over });
const MIN = 60_000;
const at = Date.now();
const obs = (over: Partial<QuotaObs>): QuotaObs => ({ machineId: 'n1', tool: 'codex', window: 'five_hour', usedPercent: 50, resetsAtMs: at + 80 * MIN, observedAtMs: at - 5 * MIN, ...over });
const names = new Map([['n1', 'Laptop'], ['n2', 'Build server']]);
const draw = (list: QuotaObs[], node: ReactNode) => renderToStaticMarkup(<QuotaProvider obs={list} machines={names}>{node}</QuotaProvider>);

describe('plan limits in the window', () => {
  beforeEach(() => setLanguage('en'));

  it('draws one progress bar per window with values, the reset time and the age', () => {
    const html = draw([obs({ usedPercent: 42 }), obs({ window: 'seven_day', usedPercent: 10 })], <QuotaSection fleet={[agent({})]} />);
    expect(html.match(/role="progressbar"/g)).toHaveLength(2);
    expect(html).toContain('aria-valuenow="42"');
    expect(html).toContain('Five hours');
    expect(html).toContain('Seven days');
    expect(html).toContain('Codex');
    expect(html).toMatch(/Resets in 1 h \d+ min/);
    expect(html).toContain('Observed 5 minutes ago');
    expect(html).toContain('42%');
    expect(html).not.toMatch(/[$€£]|USD/);
  });

  it('says Reset for a passed window with no old percentage, and Unknown with the reason when nothing was reported', () => {
    const reset = draw([obs({ usedPercent: 88, resetsAtMs: at - MIN })], <QuotaSection fleet={[]} />);
    expect(reset).toContain('Reset');
    expect(reset).not.toContain('88');
    expect(reset).not.toContain('role="progressbar"');
    const unknown = draw([], <QuotaSection fleet={[agent({ kind: 'claude' }), agent({ id: 'n2/a', kind: 'claude-code', machineId: 'n2' }), agent({ id: 'n1/s', kind: 'gemini' })]} />);
    expect(unknown).toContain('No limit information from this tool: Claude, Claude-code');
    expect(unknown.match(/data-state="unknown"/g)).toHaveLength(1);
    expect(unknown).not.toContain('Gemini');
    expect(unknown).not.toContain('role="progressbar"');
    expect(draw([], <QuotaSection fleet={[]} />)).toContain('Plan limits appear here');
  });

  it('marks stale readings and shows amber from 80 and stronger from 95 percent', () => {
    const stale = draw([obs({ window: 'minutes:30', observedAtMs: at - 50 * MIN, resetsAtMs: at + 10 * MIN })], <QuotaSection fleet={[]} />);
    expect(stale).toContain('Out of date');
    expect(stale).toContain('data-state="stale"');
    const high = draw([obs({ usedPercent: 82 })], <QuotaSection fleet={[]} />);
    expect(high).toContain('data-level="high"');
    expect(high).toContain('bg-needs-you');
    expect(draw([obs({ usedPercent: 96 })], <QuotaSection fleet={[]} />)).toContain('data-level="critical"');
    expect(draw([obs({ usedPercent: 40 })], <QuotaSection fleet={[]} />)).toContain('bg-accent');
  });

  it('keeps machines that report the same tool apart', () => {
    const html = draw([obs({ usedPercent: 30 }), obs({ machineId: 'n2', usedPercent: 90 })], <QuotaSection fleet={[]} />);
    expect(html).toContain('Laptop');
    expect(html).toContain('Build server');
    expect(html.match(/role="progressbar"/g)).toHaveLength(2);
  });

  const RINGS: readonly QuotaBar[] = [['five_hour', 82, 'high'], ['seven_day', 100, 'exhausted']].map(([window, percent, level]) => ({
    key: String(window), machineId: 'n1', machine: 'Laptop', tool: 'codex', window, state: 'fresh', percent, level, resetsAtMs: at + MIN, ageMs: MIN }) as QuotaBar);
  it('draws the five-hour window inside the weekly ring, using each percentage of a full turn', () => {
    const html = draw([obs({ usedPercent: 82 }), obs({ window: 'seven_day', usedPercent: 100 })], <QuotaSection fleet={[]} />);
    // The card's bars say it all (t-15766); the ring stays where there is no room for bars.
    expect(html).not.toContain('data-window="five_hour" data-state');
    const rings = renderToStaticMarkup(<QuotaRings windows={RINGS} />);
    expect(rings).toMatch(/<svg[^>]*aria-hidden="true"[^>]*><g data-window="five_hour" data-state="fresh">.*?r="17".*?data-tone="high".*?stroke-dasharray="82 100"/);
    expect(rings).toMatch(/<g data-window="seven_day" data-state="fresh">.*?r="27".*?data-tone="exhausted".*?stroke-dasharray="100 100"/);
    expect(html).toContain('Used up · 100%');
  });

  it('clamps a ring to a full turn even if the reading exceeds 100%', () => {
    const reading: QuotaBar = {
      key: 'quota', machineId: 'n1', machine: 'Laptop', tool: 'codex', window: 'five_hour',
      state: 'fresh', percent: 107, level: 'critical', resetsAtMs: at + MIN, ageMs: MIN,
    };
    const html = renderToStaticMarkup(<QuotaRings windows={[reading]} />);
    expect(html).toContain('data-tone="exhausted"');
    expect(html).toContain('stroke-dasharray="100 100"');
  });

  it('draws no arc for 0%, out-of-date, reset or missing readings', () => {
    const details = <AgentQuotaDetails agent={agent({})} />;
    const zero = draw([obs({ usedPercent: 0 })], details);
    expect(zero).not.toContain('stroke-dasharray');
    expect(zero).toContain('0%');
    expect(zero).toContain('No reading yet');
    const old = draw([
      obs({ observedAtMs: at - 6 * 60 * MIN }),
      obs({ window: 'seven_day', resetsAtMs: at - MIN }),
    ], details);
    expect(old).not.toContain('stroke-dasharray');
    expect(old).toContain('data-window="five_hour" data-state="stale"');
    expect(old).toContain('data-window="seven_day" data-state="reset"');
    expect(old).toContain('Out of date');
    expect(old).toContain('Reset');
  });

  it('shows shared readings only for the agent’s tool and machine', () => {
    const details = <AgentQuotaDetails agent={agent({})} />;
    const readings = [obs({ usedPercent: 71 }), obs({ machineId: 'n2', usedPercent: 92 }), obs({ tool: 'claude-code', usedPercent: 95 })];
    const html = draw(readings, details);
    expect(html).toContain('Shared plan reading for this tool on Laptop');
    expect(html).toContain('Observed 5 minutes ago');
    expect(html).toContain('71%');
    expect(html).not.toContain('92%');
    expect(html).not.toContain('95%');
    expect(draw(readings.slice(1), details)).toBe('<p class="m-0 text-xs text-muted">No reading yet</p>');
  });

  // t-11614 slice 2 (M6): the phone has no chat bar, so the usage dialog says first what that bar said of the conversation.
  it('says first what the chat bar says of the conversation: context, tokens and how long it runs', () => {
    const session = { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 31_000, contextWindow: 100_000 };
    const busy = agent({ session, tokens: 78_300, startedMs: Date.now() - 12 * MIN });
    const html = draw([obs({ usedPercent: 71 })], <AgentQuotaDetails agent={busy} />);
    expect(html).toMatch(/data-conversation-line="">.*This conversation:.*Context 31% · 78\.3K tokens used · running 12 min/);
    expect(html.indexOf('This conversation:')).toBeLessThan(html.indexOf('Shared plan reading'));
    // With no reading of the plan the row still says it, above "No reading yet".
    expect(draw([], <AgentQuotaDetails agent={busy} />)).toMatch(/This conversation:.*No reading yet/);
    // An agent that reports none of it gets no row; a closed one says no running time.
    expect(draw([obs({})], <AgentQuotaDetails agent={agent({})} />)).not.toContain('This conversation');
    expect(draw([obs({})], <AgentQuotaDetails agent={{ ...busy, closed: true }} />)).not.toContain('running');
  });

  // agent-272's N1: a context at the meter's own mark (80%) reads in the risk tone, as the meter and the phone's subtitle do.
  it('gives a context of 80% or more the risk tone, and below it none', () => {
    const at = (contextTokens: number) => draw([obs({})], <AgentQuotaDetails agent={agent({ session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens, contextWindow: 100_000 }, tokens: 21_000 })} />);
    expect(at(86_000)).toMatch(/<span class="text-risk" data-context-high="">Context 86%<\/span> · 21K tokens used/);
    expect(at(80_000)).toContain('<span class="text-risk" data-context-high="">Context 80%</span>');
    expect(at(79_000)).not.toContain('text-risk');
    expect(at(79_000)).toContain('Context 79% · 21K tokens used');
  });

  it('sits in the sidebar\'s Usage tab as a plan card, including when nothing else is there to show (t-10475)', () => {
    const html = draw([obs({ usedPercent: 70 })], <SideUsage fleet={[agent({})]} machines={[]} />);
    expect(html).toContain('data-usage-all="side"');
    expect(html).toContain('aria-valuenow="70"');
  });

  it('chips an agent only from 80 percent and hints at the start only from 95 without blocking it', () => {
    expect(draw([obs({ usedPercent: 79 })], <LimitChip agent={agent({})} />)).toBe('');
    // Near the end it stands on the kit's own amber ground, whose words are measured (kitContrast.test.ts), not on a see-through one.
    expect(draw([obs({ usedPercent: 97 })], <LimitChip agent={agent({})} />)).toContain('bg-tint-needs');
    // The Table's cell has room for the percentage alone; the words stay its name and its tooltip.
    const figure = draw([obs({ usedPercent: 97 })], <LimitChip agent={agent({})} compact figure />);
    expect(figure).toContain('>97%<');
    expect(figure).not.toContain('Limit 97%');
    expect(figure).toMatch(/aria-label="[^"]*97% of the plan limit used/);
    // t-18572: on a narrow Working card home.css picks one of the two, each with its sign and its percentage.
    const tight = draw([obs({ usedPercent: 97 })], <LimitChip agent={agent({})} tight />);
    expect(tight).toContain('data-limit-word="">Limit 97%<');
    expect(tight).toContain('data-limit-short="">97%<');
    expect(tight).toContain('<svg');
    const chip = draw([obs({ usedPercent: 82 })], <LimitChip agent={agent({})} />);
    expect(chip).toContain('Limit 82%');
    expect(chip).toContain('role="img"');
    expect(draw([obs({ usedPercent: 94 })], <StartLimitHint tool="codex" machineId="n1" />)).toBe('');
    const hint = draw([obs({ usedPercent: 97 })], <StartLimitHint tool="codex" machineId="n1" />);
    expect(hint).toContain('You can still start.');
    expect(hint).toMatch(/Resets in 1 h/);
    expect(hint).not.toContain('disabled');
    expect(draw([obs({ usedPercent: 97 })], <StartLimitHint tool="claude" machineId="n1" />)).toBe('');
  });

  it('draws a 0 % bar with no fill and a 1 % bar with a visible one, and truncates long names', () => {
    expect(draw([obs({ usedPercent: 0 })], <QuotaSection fleet={[]} />)).toContain('width:0%');
    expect(draw([obs({ usedPercent: 1 })], <QuotaSection fleet={[]} />)).toContain('width:2%');
    expect(draw([obs({ tool: 'a'.repeat(80) })], <QuotaSection fleet={[]} />)).toMatch(/class="block truncate[^"]*" title="A/);
  });

  it('says the same in Turkish', () => {
    setLanguage('tr');
    const html = draw([obs({ usedPercent: 82 })], <QuotaSection fleet={[agent({ kind: 'claude' })]} />);
    expect(html).toContain('Beş saat');
    expect(html).toContain('Limit %82');
    expect(draw([], <QuotaSection fleet={[agent({ kind: 'claude' })]} />)).toContain('Bu araçtan limit bilgisi yok');
    expect(html).toContain('Limit %82');
    setLanguage('en');
  });
});

// t-19506: the hub never sends plan limits to a person who is not the owner (ADR-0091), so nothing tells them they will come.
describe('plan limits for a person who is not the owner', () => {
  beforeEach(() => setLanguage('en'));
  const asGuest = (guest: boolean, node: ReactNode) => draw([], <GuestContext.Provider value={guest}>{node}</GuestContext.Provider>);
  const GUEST = 'Only the owner of this Agora sees plan limits here.';
  it('says so on the agent, in the side panel and on Usage, and the owner still reads that they come', () => {
    for (const node of [<AgentQuotaDetails agent={agent({})} />, <QuotaSection fleet={[]} />, <PhoneUsage fleet={[]} machines={[]} />]) {
      expect(asGuest(true, node)).toContain(GUEST);
      expect(asGuest(true, node)).not.toContain('when the agent reports them');
      expect(asGuest(false, node)).not.toContain(GUEST);
    }
    expect(asGuest(false, <QuotaSection fleet={[]} />)).toContain('Plan limits appear here');
    expect(asGuest(false, <AgentQuotaDetails agent={agent({})} />)).toContain('No reading yet');
  });
  it('gives a guest with no plan no Reset timeline button, and the owner with none keeps it', () => {
    const state = { fleet: [], machines: [] } as unknown as Parameters<typeof ResetButton>[0]['state'];
    expect(asGuest(true, <ResetButton state={state} />)).toBe('');
    expect(asGuest(false, <ResetButton state={state} />)).toContain('Reset timeline');
    expect(draw([obs({ usedPercent: 40 })], <GuestContext.Provider value><ResetButton state={state} /></GuestContext.Provider>)).toContain('data-reset-open');
  });

  it('gives no Reset timeline to a guest who sees a codex agent with no reading, and the owner keeps it', () => {
    const seen = { fleet: [agent({})], machines: [] } as unknown as Parameters<typeof ResetButton>[0]['state'];
    expect(asGuest(true, <ResetButton state={seen} />)).toBe('');
    expect(asGuest(false, <ResetButton state={seen} />)).toContain('Reset timeline');
    // On the Usage page the timeline would only list that tool with nothing to say.
    expect(asGuest(true, <PhoneUsage fleet={[agent({})]} machines={[]} />)).not.toContain('reset-card');
    expect(asGuest(false, <PhoneUsage fleet={[agent({})]} machines={[]} />)).toContain('reset-card');
  });
  it('says it in Turkish', () => {
    setLanguage('tr');
    expect(asGuest(true, <PhoneUsage fleet={[]} machines={[]} />)).toContain('Plan limitlerini burada yalnızca bu Agora’nın sahibi görür.');
  });
});
