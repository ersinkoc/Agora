// @vitest-environment jsdom
// t-17994: with 500 agents half of the window's work for one change was the list of agents, made again for the approvals, the messages and
// the boards. One change makes it once. The list asks each agent's own name once while it is made, so the asks are the makings.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const made = vi.hoisted(() => ({ agents: 0, tasks: 0 }));
vi.mock('./net/agentNames', async (original) => {
  const real = await original<typeof import('./net/agentNames')>();
  return { ...real, agentNameOf: (id: string) => { made.agents++; return real.agentNameOf(id); } };
});
vi.mock('./net/give', async (original) => {
  const real = await original<typeof import('./net/give')>();
  return { ...real, givableTasks: (...args: Parameters<typeof real.givableTasks>) => { made.tasks++; return real.givableTasks(...args); } };
});
import { agora } from './gen/agora.js';
import { App } from './App';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { setLanguage } from './i18n';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const v1 = agora.v1;

class HubSocket {
  static last: HubSocket | undefined;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  sent: Uint8Array[] = [];
  constructor(readonly url: string, readonly protocols: string[]) { HubSocket.last = this; }
  send(d: Uint8Array) { this.sent.push(d); }
  close() {}
  deliver(streamId: number, kind: number, payload: Uint8Array) {
    const b = encodeFrame({ streamId, kind, payload });
    this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
  }
}

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  window.localStorage.setItem('agora.hubToken', 'tok');
  vi.stubGlobal('WebSocket', HubSocket);
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } })));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); window.localStorage.clear(); });

const open = async () => {
  await act(async () => { root.render(<App />); });
  const s = HubSocket.last as HubSocket;
  await act(async () => {
    s.onopen?.();
    s.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    s.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 3, nodes: [{ nodeId: 'n1', hostname: 'Box', online: true }],
      workspaces: [{ workspaceId: 'n1/w', nodeId: 'n1', projectId: 'p', path: '/p' }], agentWorkspaces: [{ agentId: 'n1/agent-1', workspaceId: 'n1/w' }],
      agents: [{ agentId: 'n1/agent-1', nodeId: 'n1', kind: 'claude-code', running: true }],
      approvals: [{ approvalId: 'n1/a1', agentId: 'n1/agent-1', action: 'run_command', detail: 'echo hi', expiresAtMs: Date.now() + 600_000 }],
      recentMessages: [{ pos: 2, event: { producerId: 'n1', seq: 1, atMs: 1, messagePosted: { messageId: 'm1', fromAgentId: 'agent-1', to: 'agent-1', body: 'hello there' } } }] }).finish());
  });
  return s;
};
const change = (s: HubSocket, pos: number) => act(async () => {
  s.deliver(STREAM_EVENTS, EVENT_KIND.POSITIONED_EVENT, v1.PositionedEvent.encode({ pos, event: { producerId: 'n1', seq: pos, atMs: 2, leaseGranted: { agentId: 'agent-1', path: `src/${pos}.rs`, expiresAtMs: Date.now() + 60_000 } } }).finish());
});

it('one change makes the list of agents once, however many lists are drawn from it', async () => {
  const s = await open();
  expect(host.innerHTML).toContain('echo hi');
  made.agents = 0;
  await change(s, 4);
  expect(made.agents).toBe(1);
  await change(s, 5);
  expect(made.agents).toBe(2);
});

it('the palette\'s rows are made while it is open, and then at once', async () => {
  const s = await open();
  made.tasks = 0;
  await change(s, 4);
  expect(made.tasks).toBe(0);
  await act(async () => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true, cancelable: true })); });
  expect(document.querySelector('[role=dialog]')).not.toBeNull();
  expect(made.tasks).toBeGreaterThan(0);
});
