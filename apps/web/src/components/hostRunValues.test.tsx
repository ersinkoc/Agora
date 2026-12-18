// ADR-0190 Amendment A (t-10413 part 2): a host-mode terminal agent (WrongStack) says the provider, model and effort it runs now. The node
// sends them as the session events the window already reads, with nothing to choose: the tile's line follows the run, and no picker shows.
import { describe, expect, it, beforeEach } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import { applyEvent, emptyView, tiles } from '../net/view';
import { SessionBar } from './SessionBar';
import { configGroups } from './sessionChoice';

beforeEach(() => setLanguage('en'));

// The events as the hub sends them (`SessionConfigCategory` 4 THOUGHT_LEVEL, 3 MODEL_CONFIG; `SessionConfigType` 1 select).
const started = { producerId: 'lap', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'lap', kind: 'wrongstack',
  launchSettings: [{ id: 'provider', value: 'anthropic' }, { id: 'model', value: 'opus' }, { id: 'effort', value: 'high' }] } };
const options = (model: string) => ({ producerId: 'lap', body: 'agentSessionOptions', agentSessionOptions: { agentId: 'agent-1', currentModel: model } });
const config = (effort: string, provider: string) => ({ producerId: 'lap', body: 'agentSessionConfig', agentSessionConfig: { agentId: 'agent-1', options: [
  ...(effort ? [{ id: 'effort', category: 4, type: 1, current: effort }] : []),
  ...(provider ? [{ id: 'provider', category: 3, type: 1, current: provider }] : []),
] } });
const tileOf = (v: ReturnType<typeof emptyView>) => tiles(v, undefined, () => undefined).find((t) => t.id === 'lap/agent-1')!;

describe("a host-mode terminal's provider, model and effort", () => {
  it('start from its launch settings, then follow what the run reports', () => {
    const v = emptyView();
    applyEvent(v, 1, started as never);
    expect([tileOf(v).provider, tileOf(v).model, tileOf(v).effort]).toEqual(['anthropic', 'opus', 'high']);
    applyEvent(v, 2, options('sonnet') as never);
    applyEvent(v, 3, config('low', 'openrouter') as never);
    expect([tileOf(v).provider, tileOf(v).model, tileOf(v).effort]).toEqual(['openrouter', 'sonnet', 'low']);
  });

  it('fall back to the launch settings for a value the run says it does not know now', () => {
    const v = emptyView();
    applyEvent(v, 1, started as never);
    applyEvent(v, 2, options('') as never);
    applyEvent(v, 3, config('', '') as never);
    expect([tileOf(v).provider, tileOf(v).model, tileOf(v).effort]).toEqual(['anthropic', 'opus', 'high']);
  });

  it("start again from the launch settings when the agent's next run starts (a version 1 or screen run says none of its own)", () => {
    const v = emptyView();
    applyEvent(v, 1, started as never);
    applyEvent(v, 2, options('sonnet') as never);
    applyEvent(v, 3, config('low', 'openrouter') as never);
    applyEvent(v, 4, { producerId: 'lap', body: 'agentExited', agentExited: { agentId: 'agent-1', exitCode: 0 } } as never);
    applyEvent(v, 5, started as never);
    expect([tileOf(v).provider, tileOf(v).model, tileOf(v).effort]).toEqual(['anthropic', 'opus', 'high']);
  });

  it('show a reported provider only if it is a plain provider word', () => {
    const v = emptyView();
    applyEvent(v, 1, { ...started, agentStarted: { ...started.agentStarted, launchSettings: [] } } as never);
    applyEvent(v, 2, config('', 'Evil Corp‮') as never);
    expect(tileOf(v).provider).toBe('');
    // A bad reported one never hides a good launch setting.
    const w = emptyView();
    applyEvent(w, 1, started as never);
    applyEvent(w, 2, config('', 'Evil Corp‮') as never);
    expect(tileOf(w).provider).toBe('anthropic');
  });

  it('offer nothing to pick: no model picker, no setting chips, no "more" menu', () => {
    const v = emptyView();
    applyEvent(v, 1, started as never);
    applyEvent(v, 2, options('sonnet') as never);
    applyEvent(v, 3, config('low', 'openrouter') as never);
    const session = v.agents.get('lap/agent-1')!.session!;
    const groups = configGroups(session);
    expect([groups.chips, groups.more]).toEqual([[], []]);
    const html = renderToStaticMarkup(<SessionBar agentKey="lap/agent-1" session={session} part="controls" choose={async () => true} setConfig={async () => true} />);
    expect(html).not.toContain('aria-haspopup="menu"');
    expect(html).not.toContain('Model:');
  });
});
