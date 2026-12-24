// @vitest-environment jsdom
// t-14000: after a machine's restart a person with only the phone could not bring an interrupted agent back: the phone's ended agent
// had no Resume, Start again or Stop it first. Now it has the wide window's, through the same hook (useResume) and checks.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, ResumeAction } from '../model';
import { PhoneAgent } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const interrupted = (over: Partial<NonNullable<AgentTileModel['interrupted']>> = {}): AgentTileModel => ({
  id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p',
  state: 'finished', preview: '', closed: true, terminal: true,
  interrupted: { resumable: true, stillRunning: false, ...over } as AgentTileModel['interrupted'],
});
const draw = (agent: AgentTileModel, onResume?: (a: AgentTileModel, action: ResumeAction) => Promise<string | undefined>) =>
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} approvals={[]} machines={[]} onResolve={() => true} link="live" onOpen={() => {}} onBack={() => {}} onResume={onResume} />));
const button = (name: string) => [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === name);
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

it('offers Resume and Start again, and resumes the agent', async () => {
  const onResume = vi.fn(async () => undefined);
  draw(interrupted(), onResume);
  expect(host.textContent).toContain('It was running when its machine stopped. Resume');
  expect(button('Start again')).toBeDefined();
  act(() => button('Resume')!.click());
  await flush();
  expect(onResume).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/a' }), 'resume');
});

it('offers Stop it first while the old process still runs', () => {
  const onResume = vi.fn(async () => undefined);
  draw(interrupted({ stillRunning: true }), onResume);
  expect(host.textContent).toContain('Stop it first');
  act(() => button('Stop it')!.click());
  expect(onResume).toHaveBeenCalledWith(expect.anything(), 'stop');
});

it('says why when the machine refused, as the wide window does', async () => {
  draw(interrupted(), async () => 'agent.not_found');
  act(() => button('Resume')!.click());
  await flush();
  expect(host.querySelector('[role=alert]')).not.toBeNull();
});

it('a viewer without the right to resume gets the plain note and no buttons', () => {
  draw(interrupted());
  expect(host.textContent).toContain('It was running when its machine stopped.');
  expect(button('Resume')).toBeUndefined();
});

it("names this window's lost link, not the machine, when the hub is the one away", async () => {
  const agent = interrupted();
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} approvals={[]} machines={[]} onResolve={() => true} link="offline" onOpen={() => {}} onBack={() => {}} onResume={async () => 'node.offline'} />));
  act(() => button('Resume')!.click());
  await flush();
  expect(host.querySelector('[role=alert]')?.textContent).toBe('Your Agora could not be reached.');
  draw(interrupted(), async () => 'node.offline'); // the window's link is live: the machine is the one away
  act(() => button('Resume')!.click());
  await flush();
  expect(host.querySelector('[role=alert]')?.textContent).not.toBe('Your Agora could not be reached.');
});

it('opens an ended terminal only on request and returns to the summary with Back', () => {
  const agent = { ...interrupted(), interrupted: undefined, terminalEnded: true as const };
  const close = vi.fn();
  const connect = vi.fn(() => ({ sendInput: vi.fn(), resize: vi.fn(), close }));
  const back = vi.fn();
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} approvals={[]} machines={[]} source={{ connect }}
    onResolve={() => true} link="live" onOpen={() => {}} onBack={back} />));
  expect(connect).not.toHaveBeenCalled();
  expect(host.textContent).not.toContain('terminal is gone');
  act(() => button('Last output')!.click());
  expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
  act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Back"]')!.click());
  expect(close).toHaveBeenCalledOnce();
  expect(button('Last output')).toBeDefined();
  expect(back).not.toHaveBeenCalled();
});
