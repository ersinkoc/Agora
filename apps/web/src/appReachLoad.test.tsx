// @vitest-environment jsdom
// t-13635 (agent-305's read of row 9): Settings › Sign-in asks the hub how it is reached once when it opens, not again at every render of the
// window (the card's read hung on a function made anew at each render).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { agora } from './gen/agora.js';
import { App } from './App';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { setLanguage, t } from './i18n';
import { setIdleMinutes } from './net/idle';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const v1 = agora.v1;

class HubSocket {
  static last: HubSocket | undefined;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string, readonly protocols: string[]) { HubSocket.last = this; }
  send() {}
  close() {}
  deliver(streamId: number, kind: number, payload: Uint8Array) {
    const b = encodeFrame({ streamId, kind, payload });
    this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
  }
}

let host: HTMLElement;
let root: Root;
const fetches: string[] = [];
beforeEach(() => {
  setLanguage('en');
  setIdleMinutes(0);
  fetches.length = 0;
  vi.stubEnv('DEV', false);
  window.location.hash = '#/settings/sign-in';
  vi.stubGlobal('WebSocket', HubSocket);
  vi.stubGlobal('fetch', vi.fn(async (url: string) => { fetches.push(String(url)); return new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } }); }));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); setIdleMinutes(0); window.localStorage.clear(); window.location.hash = ''; });

const reachReads = () => fetches.filter((u) => u === '/api/reach').length;

it('reads how your Agora is reached once, not at every render of the window', async () => {
  window.localStorage.setItem('agora.hubToken', 'tok');
  await act(async () => { root.render(<App />); });
  const s = HubSocket.last as HubSocket;
  await act(async () => {
    s.onopen?.();
    s.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    s.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 3, nodes: [{ nodeId: 'n1', hostname: 'Box', online: true }] }).finish());
  });
  await vi.waitFor(() => expect(host.querySelector('#settings-reach, [data-reach]') ?? (reachReads() > 0 ? host : null)).not.toBeNull(), { timeout: 5000 });
  await act(async () => { await new Promise((r) => setTimeout(r, 50)); });
  const first = reachReads();
  expect(first).toBeGreaterThan(0);
  // Renders of the window that change nothing of the card.
  for (const m of [5, 10, 30] as const) await act(async () => { setIdleMinutes(m); await new Promise((r) => setTimeout(r, 10)); });
  expect(reachReads()).toBe(first);
  expect(t('reach-title')).not.toBe('reach-title');
});
