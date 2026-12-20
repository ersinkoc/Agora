// @vitest-environment jsdom
// ADR-0199 step 2 (t-11708): while an agent's terminal is shown on the phone, the agent's ⋯ has Send an image: it picks images and hands
// them to that terminal, which sends them as a paste does. Only for an agent whose machine and kind take images; never for a chat, a Shell
// or a closed agent. (The tool row has no room at 390 px for one more button.)
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { PaneImagesContext, onGivenImages, type PaneImagesLookup } from '../terminal/paneImages';
import type { TerminalSource } from '../terminal/source';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
const { PhoneAgent } = await import('./Phone');

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const source = {} as TerminalSource;
const takes: PaneImagesLookup = () => ({ node: 'n1', agentId: 'a', send: vi.fn(), machine: 'laptop', windows: false, prefix: '', onGranted: () => () => {} });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const show = (lookup: PaneImagesLookup | undefined, a: AgentTileModel = agent) => act(() => root.render(
  <PaneImagesContext.Provider value={lookup}>
    <PhoneAgent agent={a} agents={[a]} machines={machines} approvals={[]} source={source} onBack={() => undefined} onOpen={() => undefined} />
  </PaneImagesContext.Provider>));
const openMenu = () => act(() => { host.querySelector<HTMLButtonElement>('button[aria-label^="Actions for"]')?.click(); });
const item = () => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((el) => el.textContent?.includes('Send an image'));
const pick = () => host.querySelector<HTMLInputElement>('[data-phone-image-pick]');

describe("the phone's Send an image", () => {
  it("is in the agent's ⋯ for an agent whose terminal takes images, and opens the picker", () => {
    show(takes);
    expect(pick()?.accept).toBe('image/png,image/jpeg,image/gif,image/webp');
    expect(pick()?.multiple).toBe(true);
    expect(pick()?.hasAttribute('capture')).toBe(false);
    const opened = vi.spyOn(pick()!, 'click').mockImplementation(() => {});
    openMenu();
    expect(item()).toBeDefined();
    act(() => { item()!.click(); });
    expect(opened).toHaveBeenCalledOnce();
  });

  it('is not offered when the machine or the kind takes none, or for a closed agent', () => {
    for (const lookup of [() => 'machine' as const, () => 'kind' as const, () => undefined, undefined]) {
      show(lookup);
      expect(pick()).toBeNull();
      openMenu();
      expect(item()).toBeUndefined();
      act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    }
    show(takes, { ...agent, closed: true });
    expect(pick()).toBeNull();
  });

  it("hands the picked images to that agent's terminal, and only to it", () => {
    show(takes);
    const mine = vi.fn();
    const other = vi.fn();
    const off = [onGivenImages('n1/a', mine), onGivenImages('n1/b', other)];
    const input = pick()!;
    const files = [new File([new Uint8Array([1])], 'a.png', { type: 'image/png' }), new File([new Uint8Array([2])], 'b.png', { type: 'image/png' })];
    Object.defineProperty(input, 'files', { configurable: true, value: files });
    act(() => { input.dispatchEvent(new Event('change', { bubbles: true })); });
    expect(mine).toHaveBeenCalledOnce();
    expect(mine.mock.calls[0]![0]).toEqual(files);
    expect(other).not.toHaveBeenCalled();
    off.forEach((f) => f());
  });
});
