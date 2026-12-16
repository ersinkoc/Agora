// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CommandBody, Live } from './live';
import { useGrantFlow } from './useGrantFlow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: ReturnType<typeof createRoot>;
let flow: ReturnType<typeof useGrantFlow>;
const command = vi.fn<Live['command']>(async () => ({}));
const sign = vi.fn(async () => ({ grantId: 'fixture-grant' }));

beforeEach(async () => {
  command.mockClear();
  sign.mockClear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  function Probe() { flow = useGrantFlow({ command, sign }); return null; }
  await act(async () => root.render(<Probe />));
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

const submit: CommandBody = {
  agentPromptBound: {
    agentId: 'agent-1', expectedRunId: new Uint8Array(16), inputId: new Uint8Array(16),
    text: 'Synthetic note already reviewed in Preview',
  },
};

it('approves a grant without replaying or keeping reviewed feedback', async () => {
  await act(async () => flow.request('machine', submit));
  await act(async () => flow.allow());
  expect(command.mock.calls).toEqual([['machine', { grantCreate: { grantId: 'fixture-grant' } }]]);
  expect(sign).toHaveBeenCalledExactlyOnceWith('machine', { scope: 'agent:agent-1', commands: ['agent.prompt_bound'], kind: 'prompt' });
  expect(flow.question).toBeUndefined();
});

it('keeps only the agent-scoped grant question and declines receipt requests', async () => {
  await act(async () => flow.request('machine', submit));
  expect(flow.question?.body).toBeUndefined();
  await act(async () => flow.dismiss());
  await act(async () => flow.request('machine', { agentPromptBoundStatus: { agentId: 'agent-1' } }));
  expect(flow.question).toBeUndefined();
  expect(command).not.toHaveBeenCalled();
});

it('does not let stale allow() rejection clear busy guard for a newer question (F516999)', async () => {
  let rejectFirst!: (err: unknown) => void;
  let calls = 0;
  const localSign = vi.fn(() => {
    calls++;
    if (calls === 1) return new Promise<never>((_, rej) => { rejectFirst = rej; });
    return new Promise<never>(() => {});
  });
  function Harness({ cmd }: { cmd?: Live['command'] }) { flow = useGrantFlow({ command: cmd, sign: localSign as never }); return null; }

  await act(async () => root.render(<Harness cmd={command} />));
  act(() => { flow.request('n1', submit); });
  await act(async () => { void flow.allow(); await Promise.resolve(); });
  expect(calls).toBe(1);

  await act(async () => root.render(<Harness cmd={undefined} />));
  await act(async () => root.render(<Harness cmd={command} />));
  act(() => { flow.request('n2', submit); });
  await act(async () => { void flow.allow(); await Promise.resolve(); });
  expect(calls).toBe(2);

  await act(async () => { rejectFirst(new Error('stale')); await Promise.resolve(); });
  await act(async () => { void flow.allow(); await Promise.resolve(); });
  expect(calls).toBe(2);
});
