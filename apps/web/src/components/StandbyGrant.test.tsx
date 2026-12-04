// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { setTakeOverAccess, type TakeOverAccess } from '../net/standbyGrant';
import type { MachineModel } from '../net/view';
import { takeOverItems, TakeOverConfirm, TakeOverLine } from './StandbyGrant';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setTakeOverAccess(undefined); document.body.replaceChildren(); });

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({ id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });
const dialog = () => document.querySelector('[data-take-over-confirm]') as HTMLElement | null;
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe('the machine card\'s "take over" (ADR-0086 Amendment B, t-947)', () => {
  it('is offered only where the window can sign it, never for the hub\'s own machine, and says which way it goes', () => {
    const access: TakeOverAccess = { set: vi.fn() };
    const ask = vi.fn();
    expect(takeOverItems(machine(), undefined, ask)).toEqual([]);
    expect(takeOverItems(machine({ hubLocal: true }), access, ask)).toEqual([]);
    const [allow] = takeOverItems(machine(), access, ask);
    expect(allow?.label).toBe(t('take-over-menu-allow'));
    allow?.run?.();
    expect(ask).toHaveBeenCalledWith({ machine: machine(), allow: true });
    const [stop] = takeOverItems(machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } }), access, ask);
    expect(stop?.label).toBe(t('take-over-menu-stop'));
  });

  it('shows the card\'s line only while the machine may take over', () => {
    act(() => root.render(<TakeOverLine m={machine()} />));
    expect(host.textContent).toBe('');
    act(() => root.render(<TakeOverLine m={machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } })} />));
    expect(host.textContent).toBe(t('take-over-line'));
    act(() => root.render(<TakeOverLine m={machine({ takeOver: { allowed: false, serial: 2, signer: 'b' } })} />));
    expect(host.textContent).toBe('');
  });

  it('asks first with Cancel focused, changes it only on the press, and closes once the hub took it', async () => {
    const set = vi.fn(async () => undefined);
    setTakeOverAccess({ set });
    const onClose = vi.fn();
    act(() => root.render(<TakeOverConfirm ask={{ machine: machine(), allow: true }} onClose={onClose} />));
    expect(dialog()?.textContent).toContain(t('take-over-allow-title', { name: 'Build server' }));
    expect(document.activeElement).toBe(button(t('take-over-cancel')));
    expect(set).not.toHaveBeenCalled();
    await act(async () => { button(t('take-over-allow-confirm'))?.click(); });
    await flush();
    expect(set).toHaveBeenCalledWith('build', true);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('says why when the hub refused, and stays open', async () => {
    setTakeOverAccess({ set: async () => 'hub.standby_untrusted' });
    const onClose = vi.fn();
    act(() => root.render(<TakeOverConfirm ask={{ machine: machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } }), allow: false }} onClose={onClose} />));
    expect(dialog()?.textContent).toContain(t('take-over-stop-title', { name: 'Build server' }));
    await act(async () => { button(t('take-over-stop-confirm'))?.click(); });
    await flush();
    expect(dialog()?.textContent).toContain(t('take-over-failed-untrusted'));
    expect(onClose).not.toHaveBeenCalled();
    act(() => button(t('take-over-cancel'))?.click());
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
