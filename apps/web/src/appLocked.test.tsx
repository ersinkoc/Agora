// @vitest-environment jsdom
// t-5395 (round 9, finding 9): after this window is locked, the sign-in page says so, and that agents keep running. Only after a lock
// by this window: never on a first visit or after a sign-out (no session in this browser), and never after the hub refused the session
// (it expired, or was ended from another window); and a lock is forgotten once the person signs in again.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from './gen/agora.js';
import { App } from './App';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { setLanguage, t } from './i18n';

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
  // The built window: without a session it is the sign-in page, not the development page's demo.
  vi.stubEnv('DEV', false);
  window.location.hash = '';
  vi.stubGlobal('WebSocket', HubSocket);
  vi.stubGlobal('fetch', vi.fn(async (url: string) => new Response(url === '/api/session' ? '{"token":"tok-2"}' : '{}', { status: 200, headers: { 'content-type': 'application/json' } })));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); window.localStorage.clear(); });

const LOCKED = () => t('signin-locked');
const signInShown = () => !!host.querySelector('.signin__card');
async function open(token?: string) {
  if (token) window.localStorage.setItem('agora.hubToken', token);
  await act(async () => { root.render(<App />); });
}
async function welcome() {
  const s = HubSocket.last as HubSocket;
  await act(async () => {
    s.onopen?.();
    s.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    s.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 3, nodes: [{ nodeId: 'n1', hostname: 'Box', online: true }] }).finish());
  });
}
async function lock() {
  const button = [...host.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === t('lock-now'));
  expect(button).toBeDefined();
  await act(async () => { button?.click(); });
}
// The hub refuses the session: two connections that open and drop without a word (an expired or ended session), the second one dialled
// at once because the browser says it is back online.
async function refuse() {
  for (let i = 0; i < 2; i++) {
    const s = HubSocket.last as HubSocket;
    await act(async () => { s.onopen?.(); s.onclose?.(); });
    if (i === 0) await act(async () => { window.dispatchEvent(new Event('online')); });
  }
}

describe('the sign-in page after a lock', () => {
  it('says the window was locked and agents keep running, after Lock', async () => {
    await open('tok');
    await welcome();
    expect(signInShown()).toBe(false);
    await lock();
    expect(signInShown()).toBe(true);
    expect(host.textContent).toContain(LOCKED());
  });

  it('says nothing of a lock on a first visit or after a sign-out: no session in this browser', async () => {
    await open();
    expect(signInShown()).toBe(true);
    expect(host.textContent).not.toContain(LOCKED());
  });

  it('says nothing of a lock when the hub refused the session (expired, or ended from another window)', async () => {
    await open('tok');
    await welcome();
    await refuse();
    expect(signInShown()).toBe(true);
    expect(host.textContent).not.toContain(LOCKED());
  });

  it('forgets the lock once the person signs in again: a refusal after that is a plain sign-in page', async () => {
    await open('tok');
    await welcome();
    await lock();
    const form = host.querySelector('form.signin__form') as HTMLFormElement;
    const input = host.querySelector('input.signin__code') as HTMLInputElement;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => { form.requestSubmit(); });
    expect(signInShown()).toBe(false);
    await welcome();
    await refuse();
    expect(signInShown()).toBe(true);
    expect(host.textContent).not.toContain(LOCKED());
  });
});
