// @vitest-environment jsdom
// Real-machine run 2026-12-03: every `PreviewList` the window sends is a row in Activity, and a window asked every machine at connect
// whether or not the Preview pane was ever shown. Now it asks once the pane is shown, once per machine.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Live } from '../net/live';
import type { View } from '../net/view';
import type { HubConnection } from '../net/session';
import type { PersonRole } from '../net/role';
import type { Device } from '../net/approval';
import { usePreviews } from './usePreviews';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const hub = { url: 'wss://hub.example/ws', token: 'T' } as unknown as HubConnection;
let got: ReturnType<typeof usePreviews>;
function Probe({ api, live, nodes, role = 'owner', connection = hub, device, reviewContext }: {
  api: Live; live: View; nodes: string; role?: PersonRole; connection?: HubConnection; device?: Device; reviewContext?: string;
}) {
  got = usePreviews(connection, api, live, role, device, nodes, false, reviewContext);
  return null;
}

function pendingList(forwardId: string) {
  const result = { previewList: { forwards: [{ forwardId, port: 5173, expiresAtMs: Date.now() + 60_000, state: 1 }] } };
  let answer = () => {};
  const reply = new Promise<typeof result>(resolve => { answer = () => resolve(result); });
  return { reply, answer };
}

it('lists a forward a machine has open without an expiry', async () => {
  const command = vi.fn(async () => ({ previewList: { forwards: [{ forwardId: 'open-without-expiry', port: 5173, state: 1 }] } }));
  const api = { command } as unknown as Live;
  const live = { forwards: [] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="laptop" />); });
  await act(async () => { got?.actions.want?.(); });
  await act(async () => {});
  expect(got?.state.forwards.map((f) => f.id)).toEqual(['open-without-expiry']);
});

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

it('keeps a review across reconnects and isolates navigation, sign-ins, devices and role changes', async () => {
  const api = { command: vi.fn() } as unknown as Live;
  const live = { forwards: [] } as unknown as View;
  const device = { id: 'one' } as Device;
  const props = { api, live, device, nodes: '', reviewContext: '#/agent/laptop%2Ffirst' };
  const show = (changes: Partial<Parameters<typeof Probe>[0]> = {}) => act(async () => {
    root.render(<Probe {...props} {...changes} />);
  });
  await show();
  const first = got!.actions.reviewSession;
  first.update({ instruction: 'First note' });
  await show({ api: { command: vi.fn() } as unknown as Live, connection: { ...hub } });
  expect(got!.actions.reviewSession).toBe(first);
  for (const change of [
    { reviewContext: '#/agent/laptop%2Fsecond' },
    { connection: { ...hub, token: 'another-session' } },
    { connection: { ...hub, url: 'wss://another-hub.example/' } },
    { device: { id: 'two' } as Device },
    { role: 'viewer' as const },
  ]) {
    await show(change);
    first.update({ instruction: 'Completion from the earlier session' });
    expect(got?.actions.reviewSession.getSnapshot().instruction).not.toBe('Completion from the earlier session');
    await show();
    expect(got!.actions.reviewSession.getSnapshot().instruction).toBe('');
    expect(got!.actions.reviewSession).not.toBe(first);
  }
});

it('shows the browsers of the machines that are there, and those of one that was away again when it is back', async () => {
  const b = (node: string) => ({ node, agentId: `${node}/a`, browserId: 'b-1', kind: 'chromium', headed: true, devtoolsPort: 9222, allowOrigins: '*', atMs: 1 });
  const live = (online: boolean) => ({ forwards: [], browsers: [b('laptop'), b('server')], nodes: new Map([['laptop', { online: true }], ['server', { online }]]) }) as unknown as View;
  const api = { command: vi.fn() } as unknown as Live;
  const nodes = () => [got?.state.browsers?.map((x) => x.node), got?.state.suggestions.map((x) => x.node)];
  await act(async () => { root.render(<Probe api={api} live={live(false)} nodes="laptop" />); });
  expect(nodes()).toEqual([['laptop'], ['laptop']]);
  await act(async () => { root.render(<Probe api={api} live={live(true)} nodes={'laptop\nserver'} />); });
  expect(nodes()).toEqual([['laptop', 'server'], ['laptop', 'server']]);
});

describe('the window asks the machines for their previews', () => {
  it('only once the Preview pane is shown, and once per machine', async () => {
    const command = vi.fn(async () => ({ previewList: { forwards: [] } }));
    const api = { command } as unknown as Live;
    const live = { forwards: [] } as unknown as View;
    await act(async () => { root.render(<Probe api={api} live={live} nodes={'white\nrm-two'} />); });
    // A new view of the hub (it changes all the time) asks nothing either.
    await act(async () => { root.render(<Probe api={api} live={{ ...live } as View} nodes={'white\nrm-two'} />); });
    expect(command).not.toHaveBeenCalled();

    await act(async () => { got?.actions.want?.(); });
    expect(command.mock.calls.map((c) => (c as unknown[])[0]).sort()).toEqual(['rm-two', 'white']);
    expect(command).toHaveBeenCalledWith('white', { previewList: {} });

    // Shown again, new views: no more asks.
    await act(async () => { got?.actions.want?.(); });
    await act(async () => { root.render(<Probe api={api} live={{ ...live } as View} nodes={'white\nrm-two'} />); });
    expect(command).toHaveBeenCalledTimes(2);
  });

  it('keeps a pending list when a second machine comes online', async () => {
    const first = pendingList('first');
    const command = vi.fn((node: string) => node === 'laptop' ? first.reply : Promise.resolve({ previewList: { forwards: [] } }));
    const api = { command } as unknown as Live;
    const live = { forwards: [] } as unknown as View;
    await act(async () => { root.render(<Probe api={api} live={live} nodes="laptop" />); });
    await act(async () => { got?.actions.want?.(); });
    expect(command.mock.calls).toEqual([['laptop', { previewList: {} }]]);

    await act(async () => { root.render(<Probe api={api} live={live} nodes={'laptop\nsecond'} />); });
    expect(command.mock.calls).toEqual([['laptop', { previewList: {} }], ['second', { previewList: {} }]]);
    await act(async () => { first.answer(); });
    expect(got?.state.forwards.map((f) => f.id)).toEqual(['first']);
  });

  it('ignores a pending answer from a replaced client or a period without preview access', async () => {
    const old = pendingList('old-client');
    const before = pendingList('old-access');
    const after = pendingList('current');
    const first = { command: vi.fn(() => old.reply) } as unknown as Live;
    const command = vi.fn().mockReturnValueOnce(before.reply).mockReturnValueOnce(after.reply);
    const second = { command } as unknown as Live;
    const live = { forwards: [] } as unknown as View;
    await act(async () => { root.render(<Probe api={first} live={live} nodes="laptop" />); });
    await act(async () => { got?.actions.want?.(); });
    await act(async () => { root.render(<Probe api={second} live={live} nodes="laptop" />); });
    await act(async () => { root.render(<Probe api={second} live={live} nodes="laptop" role="viewer" />); });
    expect(got).toBeUndefined();
    await act(async () => { root.render(<Probe api={second} live={live} nodes="laptop" />); });

    await act(async () => { old.answer(); before.answer(); });
    expect(command).toHaveBeenCalledTimes(2);
    expect(got?.state.forwards).toEqual([]);
    await act(async () => { after.answer(); });
    expect(got?.state.forwards.map((f) => f.id)).toEqual(['current']);
  });
});

// t-10930: a suggestion the Preview pane has not shown is unseen (More ⋯ carries a dot) until the pane shows it or it is dismissed; a
// newer one for the same machine and port is unseen again, and a dismissed one is gone from this window.
it('says whether a suggestion is unseen until the pane shows it or it is dismissed', async () => {
  const api = { command: vi.fn() } as unknown as Live;
  const first = { node: 'laptop', agentId: 'laptop/agent-1', port: 5173, note: '', atMs: 5 };
  let live = { forwards: [], previewSuggestions: [first] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="laptop" />); });
  expect(got?.state.unseen).toBe(true);
  await act(async () => { got?.actions.seen?.('laptop', 5); });
  expect(got?.state.unseen).toBe(false);
  // The pane showing an older time never marks a newer one seen.
  const newer = { ...first, atMs: 9 };
  live = { forwards: [], previewSuggestions: [newer] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="laptop" />); });
  await act(async () => { got?.actions.seen?.('laptop', 5); });
  expect(got?.state.unseen).toBe(true);
  await act(async () => { got?.actions.dismiss?.(newer); });
  expect(got?.state.suggestions).toEqual([]);
  expect(got?.state.unseen).toBe(false);
  // A newer suggestion for the dismissed port shows again.
  live = { forwards: [], previewSuggestions: [{ ...first, atMs: 12 }] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="laptop" />); });
  expect(got?.state.suggestions.map((s) => s.atMs)).toEqual([12]);
  expect(got?.state.unseen).toBe(true);
});

// t-10963: the times are each machine's own clock, so "seen" is kept per machine: a machine whose clock runs ahead never hides a later
// suggestion of a machine whose clock runs behind.
it('keeps what the pane has shown per machine, since their clocks differ', async () => {
  const api = { command: vi.fn() } as unknown as Live;
  const fast = { node: 'fast', agentId: 'fast/agent-1', port: 3000, note: '', atMs: 9_000 };
  const slow = { node: 'slow', agentId: 'slow/agent-1', port: 5173, note: '', atMs: 100 };
  let live = { forwards: [], previewSuggestions: [fast] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="fast,slow" />); });
  await act(async () => { got?.actions.seen?.('fast', 9_000); });
  expect(got?.state.unseen).toBe(false);
  live = { forwards: [], previewSuggestions: [fast, slow] } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="fast,slow" />); });
  expect(got?.state.unseen).toBe(true);
});

it('does not list a suggested port of an agent that ended, and keeps those of agents it does not know (t-11655)', async () => {
  const api = { command: vi.fn() } as unknown as Live;
  const live = {
    forwards: [],
    agents: new Map([['laptop/agent-1', { running: true }], ['laptop/agent-2', { running: false }]]),
    previewSuggestions: [
      { node: 'laptop', agentId: 'laptop/agent-1', port: 3000, note: '', atMs: 1 },
      { node: 'laptop', agentId: 'laptop/agent-2', port: 3001, note: '', atMs: 2 },
      { node: 'laptop', agentId: 'laptop/agent-9', port: 3002, note: '', atMs: 3 },
      { node: 'laptop', agentId: '', port: 3003, note: '', atMs: 4 },
    ],
  } as unknown as View;
  await act(async () => { root.render(<Probe api={api} live={live} nodes="" />); });
  expect(got?.state.suggestions.map((s) => s.port)).toEqual([3000, 3002, 3003]);
});
