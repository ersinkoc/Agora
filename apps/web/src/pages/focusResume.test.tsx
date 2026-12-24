// @vitest-environment jsdom
// t-14151: the full page of an agent stopped with its machine said only that it ended; Resume and Start again were on the Agents place and
// the phone. It has them now, through the same hook (useResume) and the same buttons (EndedActions).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, ResumeAction, SessionModel } from '../model';
import { Focus } from '../screens';
import { SessionBar } from '../components/SessionBar';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const base: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1',
  workspace: 'w', project: 'p', state: 'finished', preview: '', closed: true, terminal: true, terminalEnded: true };
const interrupted = (terminal: boolean, over: Partial<NonNullable<AgentTileModel['interrupted']>> = {}): AgentTileModel => ({
  ...base, terminal, terminalEnded: terminal || undefined, interrupted: { resumable: true, stillRunning: false, ...over } as AgentTileModel['interrupted'] });
type OnResume = (a: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
const draw = (agent: AgentTileModel, onResume?: OnResume, stale = false) => act(() => root.render(<Focus agent={agent} onBack={() => {}} onResume={onResume} stale={stale} />));
const button = (name: string) => [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === name);
const press = async (name: string) => { act(() => button(name)!.click()); await act(async () => { await Promise.resolve(); await Promise.resolve(); }); };

describe('the full page of an ended agent', () => {
  it.each([['a terminal agent', true], ['a chat agent', false]])('brings back %s its machine stopped with', async (_, terminal) => {
    const onResume = vi.fn(async () => undefined);
    draw(interrupted(terminal), onResume);
    await press('Resume');
    expect(onResume).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/a' }), 'resume');
    await press('Start again');
    expect(onResume).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'n1/a' }), 'again');
  });

  it('offers only Stop it while the old process still runs', async () => {
    const onResume = vi.fn(async () => undefined);
    draw(interrupted(true, { stillRunning: true }), onResume);
    expect(button('Resume')).toBeUndefined();
    await press('Stop it');
    expect(onResume).toHaveBeenCalledWith(expect.anything(), 'stop');
  });

  it('offers Resume for one that ended by itself and can go on', () => {
    draw({ ...base, restartable: { resumable: true } } as AgentTileModel, async () => undefined);
    expect(button('Resume')).toBeDefined();
    expect(button('Start again')).toBeUndefined();
  });

  it('says why it was refused, and names the lost link when that is the reason', async () => {
    draw(interrupted(true), async () => 'agent.not_found');
    await press('Resume');
    expect(host.querySelector('[data-ended-actions] [role=alert]')).not.toBeNull();
    draw(interrupted(true), async () => 'node.offline', true);
    await press('Resume');
    expect(host.querySelector('[data-ended-actions] [role=alert]')?.textContent).toBe('Your Agora could not be reached.');
  });

  it('offers nothing to a person who may not, for an agent that cannot go on, or while it runs', () => {
    draw(interrupted(true));
    expect(button('Resume') ?? button('Start again')).toBeUndefined();
    draw(base, async () => undefined);
    expect(button('Resume') ?? button('Start again')).toBeUndefined();
    draw({ ...interrupted(false), closed: false, state: 'working' }, async () => undefined);
    expect(button('Resume') ?? button('Start again')).toBeUndefined();
  });
});

describe('the settings of an ended agent', () => {
  const opt = (id: string, name: string) => ({ id, name, description: '', skipsPermissions: false });
  const session = { modes: [opt('ask', 'Ask first'), opt('plan', 'Plan')], models: [opt('m1', 'Model Large')], currentMode: 'ask', currentModel: 'm1',
    contextTokens: 0, contextWindow: 0 } as SessionModel;
  it.each([['wide', false], ['compact', true]])('are read, not opened (%s)', (_, compact) => {
    const bar = (disabled: boolean) => act(() => root.render(<SessionBar part="controls" agentKey="n1/a" session={session} choose={async () => true} disabled={disabled} compact={compact} />));
    bar(false);
    expect(host.querySelectorAll('button').length).toBeGreaterThan(0);
    bar(true);
    expect(host.querySelectorAll('button').length).toBe(0);
    expect(host.textContent).toContain('Ask first');
    expect(host.textContent).toContain('Model Large');
  });
});
