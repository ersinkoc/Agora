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
import { closeAsk } from './net/closeAgent';
import { copyRefused } from './net/copyRefused';
import { savePlace } from './shell/nav';
import { giveAsk } from './net/give';
import { resetHandOns, startHandOn } from './net/handingOn';
import { resetInstalls, startInstall } from './net/installing';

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

// F518906: what the person before had going (an install, a hand-on with its task's title) is never in the next person's status bar.
it('shows the next person nothing of the work the person before them started', async () => {
  resetHandOns(); resetInstalls();
  await open('tok');
  await welcome();
  act(() => {
    startHandOn({ key: 'h1', task: 'Secret plan', machine: 'Box', projectId: 'p', startedMs: Date.now() });
    startInstall({ node: 'n1', installId: 'i1', name: 'Claude Code', startedMs: Date.now() });
  });
  const bar = () => { const f = host.querySelector('footer.shell-status'); return `${f?.textContent ?? ''}\n${[...(f?.querySelectorAll('[title]') ?? [])].map((e) => e.getAttribute('title')).join('\n')}`; };
  expect(bar()).toContain('Secret plan');
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await welcome();
  expect(bar()).not.toContain('Secret plan');
  expect(bar()).not.toContain('Claude Code');
});

// F518907: a Give dialog the person before left open is never opened for the next person.
it('does not open the Give dialog of the person before for the next person', async () => {
  giveAsk.cancel();
  await open('tok');
  await welcome();
  act(() => giveAsk.ask({ key: 'p/t-9', projectId: 'p', taskId: 't-9', project: 'Release', title: 'Secret plan' }));
  const shown = () => [...document.querySelectorAll('[role=dialog]')].some((d) => d.textContent?.includes('Secret plan'));
  expect(shown()).toBe(true);
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await welcome();
  expect(shown()).toBe(false);
});

// F518908: a copy the browser refused shows its text to be copied by hand; that text is the person's, never the next person's.
it('does not show the next person the text of a copy the person before could not make', async () => {
  copyRefused.close();
  await open('tok');
  await welcome();
  act(() => copyRefused.show('ghp_secret-token-of-A'));
  const seen = () => (document.body.textContent ?? '').includes('ghp_secret-token-of-A');
  expect(seen()).toBe(true);
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await welcome();
  expect(seen()).toBe(false);
});

// F518909: a Close agent confirm the person before left open is never shown to the next person, who would confirm the end of somebody
// else's agent under their own name.
it('does not show the next person the Close agent confirm the person before left open', async () => {
  closeAsk.cancel();
  savePlace('agents');
  window.location.hash = '#/';
  await act(async () => { window.localStorage.setItem('agora.hubToken', 'tok'); root.render(<App />); });
  const s = HubSocket.last as HubSocket;
  const agents = async (sock: HubSocket) => act(async () => {
    sock.onopen?.();
    sock.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    sock.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 3, nodes: [{ nodeId: 'n1', hostname: 'Box', online: true }],
      agents: [{ agentId: 'n1/a1', nodeId: 'n1', kind: 'codex', running: true }] }).finish());
    await new Promise((r) => setTimeout(r, 150));
  });
  await agents(s);
  act(() => closeAsk.ask('n1/a1', 'row'));
  const shown = () => (document.body.textContent ?? '').includes(t('close-keep'));
  expect(shown()).toBe(true);
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await agents(HubSocket.last as HubSocket);
  expect(shown()).toBe(false);
});

// F518909: the session's memory is forgotten when the session ends (Lock), not only at the next sign-in, and never over a dropped link of
// the same session.
it('forgets the session\'s memory at Lock, before anyone signs in, and keeps it over a dropped link', async () => {
  resetHandOns(); resetInstalls(); copyRefused.close(); giveAsk.cancel();
  await open('tok');
  await welcome();
  const fill = () => act(() => {
    startHandOn({ key: 'h1', task: 'Secret plan', machine: 'Box', projectId: 'p', startedMs: Date.now() });
    copyRefused.show('ghp_secret');
    giveAsk.ask({ key: 'p/t-9', projectId: 'p', taskId: 't-9', project: 'Release', title: 'Secret plan' });
  });
  const held = () => [!!giveAsk.get(), copyRefused.get() !== undefined, (host.querySelector('footer.shell-status [title]')?.getAttribute('title') ?? '').includes('Secret plan')];
  fill();
  const s = HubSocket.last as HubSocket;
  await act(async () => { s.onclose?.(); window.dispatchEvent(new Event('online')); });
  await welcome();
  expect(held()).toEqual([true, true, true]);
  await lock();
  expect([!!giveAsk.get(), copyRefused.get() !== undefined]).toEqual([false, false]);
});

// F518909 (agent-305's question): App's connection effect runs after its children's effects at the first load; an ask made as the window
// opens is not forgotten by it.
it('keeps an ask made as the window opens, before its connection effect runs', async () => {
  giveAsk.cancel();
  giveAsk.ask({ key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'Release', title: 'Asked at once' });
  await open('tok');
  await welcome();
  expect([...document.querySelectorAll('[role=dialog]')].some((d) => d.textContent?.includes('Asked at once'))).toBe(true);
  giveAsk.cancel();
});

// F518910: a start window the person before left open (App's `starting`, with a Start again's folder, kind, account and session) is never
// opened again for the next person who signs in.
it('does not open the start window the person before left open for the next person', async () => {
  const tick = async (n: number) => { for (let i = 0; i < n; i++) await act(async () => { await new Promise((r) => setTimeout(r, 50)); }); };
  await open('tok');
  await welcome();
  await tick(2);
  await act(async () => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true })); });
  await tick(1);
  await act(async () => { (document.getElementById('palette-agent.start') as HTMLElement | null)?.click(); });
  await tick(3);
  expect(document.querySelector('.start-window')).not.toBeNull();
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await welcome();
  await tick(3);
  expect(document.querySelector('.start-window')).toBeNull();
});

// F518911: every window or question of App the person before left open (here the Plugins window) is closed when their session ends.
it('does not open the Plugins window the person before left open for the next person', async () => {
  const tick = async (n: number) => { for (let i = 0; i < n; i++) await act(async () => { await new Promise((r) => setTimeout(r, 50)); }); };
  await open('tok');
  await welcome();
  await tick(2);
  await act(async () => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true })); });
  await tick(1);
  await act(async () => { (document.getElementById('palette-plugins.open') as HTMLElement | null)?.click(); });
  await tick(3);
  const shown = () => [...document.querySelectorAll('[role=dialog]')].some((d) => d.textContent?.includes(t('plugins-title')));
  expect(shown()).toBe(true);
  await lock();
  const form = host.querySelector('form.signin__form') as HTMLFormElement;
  const input = host.querySelector('input.signin__code') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'AB12-CD34');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => { form.requestSubmit(); });
  await welcome();
  await tick(3);
  expect(shown()).toBe(false);
});

// F518911: a dropped link that comes back for the same session keeps the open window and what was typed in it.
it('keeps an open start window and the words typed in it over a dropped link of the same session', async () => {
  const tick = async (n: number) => { for (let i = 0; i < n; i++) await act(async () => { await new Promise((r) => setTimeout(r, 50)); }); };
  await open('tok');
  await welcome();
  await tick(2);
  await act(async () => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true })); });
  await tick(1);
  await act(async () => { (document.getElementById('palette-agent.start') as HTMLElement | null)?.click(); });
  await tick(3);
  const path = () => document.querySelector<HTMLInputElement>(`.start-window input[aria-label="${t('start-directory')}"]`);
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(path(), '/home/me/project');
    path()?.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const s = HubSocket.last as HubSocket;
  await act(async () => { s.onclose?.(); window.dispatchEvent(new Event('online')); });
  await welcome();
  await tick(3);
  expect(path()?.value).toBe('/home/me/project');
});
