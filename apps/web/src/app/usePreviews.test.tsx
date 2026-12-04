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
import { usePreviews } from './usePreviews';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const hub = { url: 'wss://hub.example/ws', token: 'T' } as unknown as HubConnection;
let got: ReturnType<typeof usePreviews>;
function Probe({ api, live, nodes, role = 'owner' }: { api: Live; live: View; nodes: string; role?: PersonRole }) {
  got = usePreviews(hub, api, live, role, undefined, nodes);
  return null;
}

function pendingList(forwardId: string) {
  const result = { previewList: { forwards: [{ forwardId, port: 5173, expiresAtMs: Date.now() + 60_000, state: 1 }] } };
  let answer = () => {};
  const reply = new Promise<typeof result>(resolve => { answer = () => resolve(result); });
  return { reply, answer };
}

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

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
