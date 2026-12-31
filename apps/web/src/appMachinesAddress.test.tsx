// @vitest-environment jsdom
// External Machines links must keep their section when App hands them to the window, including after the phone widens.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import { agora } from './gen/agora.js';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { requestPlace, takePlaceRequest } from './layout/requests';
import { forgetLoaded } from './layout/store';
import { ownAddress } from './shell/nav';
import { PHONE_QUERY } from './phone/nav';
import { setLanguage } from './i18n';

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

describe('Machines external addresses at the whole-window boundary', () => {
  let host: HTMLDivElement, root: Root;
  beforeEach(async () => {
    setLanguage('en');
    localStorage.clear();
    forgetLoaded();
    takePlaceRequest();
    ownAddress('');
    history.replaceState(null, '', '#/agents');
    vi.stubEnv('DEV', false);
    vi.stubGlobal('WebSocket', HubSocket);
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } })));
    localStorage.setItem('agora.hubToken', 'tok');
    host = document.body.appendChild(document.createElement('div'));
    root = createRoot(host);
    await act(async () => root.render(<App />));
    const socket = HubSocket.last as HubSocket;
    await act(async () => {
      socket.onopen?.();
      socket.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: v1.PersonRole.PERSON_ROLE_OWNER }).finish());
      socket.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 1, nodes: [{ nodeId: 'node-1', hostname: 'Box', online: true }] }).finish());
    });
    await vi.waitFor(() => expect(host.querySelector('main[data-place=agents]')).not.toBeNull(), { timeout: 5000 });
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    takePlaceRequest();
    ownAddress('');
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
    localStorage.clear();
    forgetLoaded();
    history.replaceState(null, '', '/');
  });

  it.each([
    ['#/machines', 'main[data-place=machines] [data-machines-tab=health]'],
    ['#/machines/node-1', '#machine-node-1[data-part=overview]'],
    ['#/machines?view=jobs', '[data-fleet-jobs]'],
    ['#/machines?view=updates', '[data-fleet-updates]'],
  ])('opens %s and keeps that address', async (hash, selector) => {
    await act(async () => {
      history.replaceState(null, '', hash);
      window.dispatchEvent(new HashChangeEvent('hashchange'));
    });
    await vi.waitFor(() => expect(host.querySelector(selector)).not.toBeNull(), { timeout: 5000 });
    expect(location.hash).toBe(hash);
  });

  // t-18101: a link opened in the moment the window becomes wide. The window draws its wide layout before the hashchange tells it of the
  // link, so it must not write the page it was on over the address that is there by then.
  it.each(['#/machines/node-1', '#/projects/p-shop'])('keeps a link opened as the phone widens from %s', async from => {
    let narrow = true;
    const heard = new Set<() => void>();
    vi.stubGlobal('matchMedia', (query: string) => ({ media: query, get matches() { return narrow && query === PHONE_QUERY; },
      addEventListener: (_: string, cb: () => void) => heard.add(cb), removeEventListener: (_: string, cb: () => void) => heard.delete(cb) }));
    await act(async () => { heard.forEach(cb => cb()); root.render(<App key="phone" />); });
    await act(async () => { history.replaceState(null, '', from); window.dispatchEvent(new HashChangeEvent('hashchange')); });
    expect(host.querySelector('main[data-place]')).toBeNull();
    const link = '#/agent/node-1%2Fagent-7';
    await act(async () => { history.replaceState(null, '', link); narrow = false; heard.forEach(cb => cb()); });
    expect(location.hash).toBe(link);
    await act(async () => { window.dispatchEvent(new HashChangeEvent('hashchange')); });
    expect(location.hash).toBe(link);
  });

  it('leaves an unrecognised query address alone instead of turning it into a machine or a fleet page', async () => {
    await act(async () => {
      history.replaceState(null, '', '#/machines?view=unrecognised');
      window.dispatchEvent(new HashChangeEvent('hashchange'));
    });
    expect(location.hash).toBe('#/machines?view=unrecognised');
    expect(host.querySelector('[data-fleet-jobs], [data-fleet-updates]')).toBeNull();
  });

  it('uses the ordinary Machines address for a section the window does not know', async () => {
    await act(async () => { requestPlace('machines', undefined, { section: 'unrecognised', replace: true }); });
    await vi.waitFor(() => expect(host.querySelector('main[data-place=machines] [data-machines-tab=health]')).not.toBeNull(), { timeout: 5000 });
    expect(location.hash).toBe('#/machines');
  });

  it('keeps the opened All row through its real machine page and the fleet Jobs page', async () => {
    await act(async () => { requestPlace('machines'); });
    await vi.waitFor(() => expect(host.querySelector('[data-machine-health-row=node-1] .machine-list__toggle')).not.toBeNull(), { timeout: 5000 });
    await act(async () => host.querySelector<HTMLButtonElement>('[data-machine-health-row=node-1] .machine-list__toggle')!.click());
    await act(async () => host.querySelector<HTMLAnchorElement>('[data-machine-health-row=node-1] [data-machine-page]')!.click());
    await vi.waitFor(() => expect(host.querySelector('#machine-node-1[data-part=overview]')).not.toBeNull());
    await act(async () => { requestPlace('machines'); });
    await vi.waitFor(() => expect(host.querySelector('[data-machine-health-row=node-1] [aria-expanded=true]')).not.toBeNull());
    await act(async () => { requestPlace('machines', undefined, { section: 'jobs' }); });
    await vi.waitFor(() => expect(host.querySelector('[data-fleet-jobs]')).not.toBeNull());
    await act(async () => { requestPlace('machines'); });
    await vi.waitFor(() => expect(host.querySelector('[data-machine-health-row=node-1] [data-machine-inline]')).not.toBeNull());
  });
});
