// @vitest-environment jsdom
// t-13635 row 2: the idle lock of a running window follows a change of it made anywhere in this browser: a settings file applied here, or
// another window of this browser. Before, the window kept the minutes it read at its start until a reload, while the file said "applied".
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { agora } from './gen/agora.js';
import { App } from './App';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { setLanguage, t } from './i18n';
import { importSettings } from './settings/transfer';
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
beforeEach(() => {
  setLanguage('en');
  setIdleMinutes(0);
  vi.stubEnv('DEV', false);
  window.location.hash = '#/settings/sign-in';
  vi.stubGlobal('WebSocket', HubSocket);
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } })));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); window.localStorage.clear(); window.location.hash = ''; });

async function signedIn() {
  window.localStorage.setItem('agora.hubToken', 'tok');
  await act(async () => { root.render(<App />); });
  const s = HubSocket.last as HubSocket;
  await act(async () => {
    s.onopen?.();
    s.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    s.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 3, nodes: [{ nodeId: 'n1', hostname: 'Box', online: true }] }).finish());
  });
  // Settings' sections are drawn by a part of the window loaded when first needed.
  await vi.waitFor(() => expect(idleRow()).not.toBeNull(), { timeout: 5000 });
}
const idleRow = () => {
  const label = [...host.querySelectorAll('[id]')].find((el) => el.textContent === t('idle-lock'));
  return label ? host.querySelector<HTMLSelectElement>(`select[aria-labelledby="${label.id}"]`) : null;
};

it('follows a settings file applied in this window at once', async () => {
  await signedIn();
  expect(idleRow()?.value).toBe('0');
  let said: ReturnType<typeof importSettings> | undefined;
  await act(async () => { said = importSettings(JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'idle-lock': 5 } })); });
  expect(said).toMatchObject({ bad: false, applied: 1 });
  expect(idleRow()?.value).toBe('5');
});

it('follows another window of this browser', async () => {
  await signedIn();
  expect(idleRow()?.value).toBe('0');
  await act(async () => {
    window.localStorage.setItem('agora.idleLock', '10');
    window.dispatchEvent(new StorageEvent('storage', { key: 'agora.idleLock', newValue: '10' }));
  });
  expect(idleRow()?.value).toBe('10');
});

it('never undoes a lock: a window that locked stays locked whatever the idle lock becomes', async () => {
  await signedIn();
  const button = [...host.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === t('lock-now'));
  expect(button).toBeDefined();
  await act(async () => { button?.click(); });
  const locked = () => !!host.querySelector('.signin__card');
  expect(locked()).toBe(true);
  await act(async () => { importSettings(JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'idle-lock': 60 } })); });
  await act(async () => {
    window.localStorage.setItem('agora.idleLock', '0');
    window.dispatchEvent(new StorageEvent('storage', { key: 'agora.idleLock', newValue: '0' }));
  });
  expect(locked()).toBe(true);
});
