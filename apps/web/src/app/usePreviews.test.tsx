// @vitest-environment jsdom
// Real-machine run 2026-12-03: every `PreviewList` the window sends is a row in Activity, and a window asked every machine at connect
// whether or not the Preview pane was ever shown. Now it asks once the pane is shown, once per machine.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Live } from '../net/live';
import type { View } from '../net/view';
import type { HubConnection } from '../net/session';
import { usePreviews } from './usePreviews';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const hub = { url: 'wss://hub.example/ws', token: 'T' } as unknown as HubConnection;
let got: ReturnType<typeof usePreviews>;
function Probe({ api, live, nodes }: { api: Live; live: View; nodes: string }) {
  got = usePreviews(hub, api, live, 'owner', undefined, nodes);
  return null;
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
});
