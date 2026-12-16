// @vitest-environment jsdom
import { act, StrictMode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { setAutoTakeoverHost, type Listed } from '../net/autoTakeover';
import type { HubRecord } from '../net/hubRecord';
import type { MachineModel } from '../net/view';
import { AutoTakeoverDialog, AutoTakeoverStrip, startRows } from './AutoTakeover';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); setAutoTakeoverHost(undefined); document.body.replaceChildren(); });

const NOW = 1_800_000_000_000;
const allowed = { allowed: true, serial: 1, signer: 'b' };
const machine = (id: string, extra: Partial<MachineModel> = {}): MachineModel =>
  ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: NOW, takeOver: allowed, ...extra });
const machines = [machine('blackview', { hubLocal: true }), machine('gmktec'), machine('mac', { os: 'darwin' }), machine('white', { os: 'windows' })];
const onRecord: HubRecord = {
  takeoverHubNodeId: 'blackview', autoTakeoverUntilMs: NOW + 86_400_000, takeoverSignature: new Uint8Array(64),
  takeoverMembers: [{ nodeId: 'mac', candidate: true }, { nodeId: 'white', candidate: false }],
};

function host_(record?: HubRecord, answer?: string) {
  const calls: Array<{ list: readonly Listed[] | null; days: number }> = [];
  setAutoTakeoverHost({ record, access: { set: async (list, days) => { calls.push({ list, days }); return answer; } } });
  return calls;
}
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === text);

describe('automatic take-over on the Machines place (ADR-0086 Amendment E)', () => {
  it('shows nothing where the window cannot sign it, or with fewer than two machines allowed', () => {
    act(() => root.render(<AutoTakeoverStrip machines={machines} now={NOW} onSet={() => {}} onOff={() => {}} />));
    expect(host.querySelector('[data-auto-takeover]')).toBeNull();
    act(() => host_());
    act(() => root.render(<AutoTakeoverStrip machines={[machines[0]!, machines[1]!]} now={NOW} onSet={() => {}} onOff={() => {}} />));
    expect(host.querySelector('[data-auto-takeover]')).toBeNull();
  });

  it('says it is off and what it would do, or on until its end with the list in order', () => {
    act(() => host_());
    let set = 0;
    act(() => root.render(<AutoTakeoverStrip machines={machines} now={NOW} onSet={() => { set++; }} onOff={() => {}} />));
    expect(host.querySelector('[data-auto-takeover]')?.getAttribute('data-auto-takeover')).toBe('off');
    expect(host.textContent).toContain('Off. 3 machines here may take over this Agora.');
    act(() => button('Set up…')?.click());
    expect(set).toBe(1);
    act(() => host_(onRecord));
    act(() => root.render(<AutoTakeoverStrip machines={machines} now={NOW} onSet={() => {}} onOff={() => {}} />));
    expect(host.querySelector('[data-auto-takeover]')?.getAttribute('data-auto-takeover')).toBe('on');
    expect(host.textContent).toContain('1. mac: can take over');
    expect(host.textContent).toContain('2. white: only votes');
    expect(button('Turn off…')).toBeDefined();
  });

  it('starts from the list in force, then the others; Windows only votes', () => {
    expect(startRows(machines, onRecord.takeoverMembers!.map((m) => ({ nodeId: m.nodeId ?? '', candidate: !!m.candidate }))))
      .toEqual([{ id: 'mac', on: true, candidate: true }, { id: 'white', on: true, candidate: false }, { id: 'gmktec', on: false, candidate: true }]);
    expect(startRows(machines, [])).toEqual([
      { id: 'gmktec', on: true, candidate: true }, { id: 'mac', on: true, candidate: true }, { id: 'white', on: true, candidate: false },
    ]);
  });

  it('sends the chosen list in order with its length only on the press, and shows a refusal', async () => {
    const calls = host_(undefined, 'auto-takeover-failed-standby');
    act(() => root.render(<AutoTakeoverDialog machines={machines} now={NOW} onClose={() => {}} />));
    // Windows' role cannot be changed.
    const roles = [...document.querySelectorAll<HTMLSelectElement>('select')];
    expect(roles.map((r) => r.disabled)).toEqual([false, false, true]);
    // mac first, then gmktec; white off the list; 30 days.
    const up = document.querySelector<HTMLButtonElement>('[aria-label="Move mac up"]');
    act(() => up?.click());
    const white = document.querySelector<HTMLInputElement>('[data-auto-takeover-row="white"] input[type=checkbox]');
    act(() => white?.click());
    const thirty = [...document.querySelectorAll<HTMLInputElement>('input[type=radio]')][1];
    act(() => thirty?.click());
    expect(calls).toEqual([]);
    await act(async () => button('Turn on')?.click());
    expect(calls).toEqual([{ list: [{ nodeId: 'mac', candidate: true }, { nodeId: 'gmktec', candidate: true }], days: 30 }]);
    expect(document.querySelector('[role=alert]')?.textContent).toContain('has not connected its copy since this Agora started');
  });

  it('needs two machines with one able to take over before it can be turned on; turning off sends no list', async () => {
    const calls = host_(onRecord);
    act(() => root.render(<AutoTakeoverDialog machines={machines} now={NOW} onClose={() => {}} />));
    for (const id of ['white', 'gmktec']) {
      const box = document.querySelector<HTMLInputElement>(`[data-auto-takeover-row="${id}"] input[type=checkbox]`);
      if (box?.checked) act(() => box.click());
    }
    expect(button('Turn on')?.disabled).toBe(true);
    expect(document.body.textContent).toContain('Choose at least two machines');
    act(() => root.render(<AutoTakeoverDialog key="off" machines={machines} now={NOW} off onClose={() => {}} />));
    await act(async () => button('Turn off')?.click());
    expect(calls).toEqual([{ list: null, days: 7 }]);
  });

  it('completes and closes under React StrictMode (F516911)', async () => {
    host_();
    let closed = 0;
    await act(async () => root.render(<StrictMode><AutoTakeoverDialog machines={machines} now={NOW} onClose={() => { closed++; }} /></StrictMode>));
    await act(async () => button('Turn on')?.click());
    expect(closed).toBe(1);
  });
});
