// @vitest-environment jsdom
// t-11990: the phone's agent sheet closes on the phone's Back and on a swipe down from its grab or head, and leaves no history entry
// behind when it closes another way.
import { act, StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { AgentSheet, SHEET_SWIPE_CLOSE } from './AgentSheet';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent = { id: 'n/a', name: 'claude · amber' } as AgentTileModel;
const onEntry = () => !!(history.state as { agoraSheet?: boolean } | null)?.agoraSheet;
const popped = () => new Promise<void>(done => window.addEventListener('popstate', () => setTimeout(done, 0), { once: true }));
const settled = () => act(() => new Promise<void>(done => setTimeout(done, 20)));

let root: ReturnType<typeof createRoot>;
let host: HTMLElement;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  act(() => root.unmount());
  host.remove();
  await settled();
});

const open = (onClose: () => void, strict = false) => act(() => root.render(strict
  ? <AgentSheetStrict onClose={onClose} />
  : <AgentSheet agent={agent} onClose={onClose}><div className="ide-card-back-head" data-sheet-drag><button type="button">x</button></div></AgentSheet>));
function AgentSheetStrict({ onClose }: { onClose: () => void }) {
  return <StrictMode><AgentSheet agent={agent} onClose={onClose}><p>back</p></AgentSheet></StrictMode>;
}
const sheet = () => document.querySelector('[data-agent-sheet]') as HTMLElement;
const pointer = (el: Element, type: string, clientY: number) =>
  act(() => { el.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 1, clientY })); });
const drag = (from: Element, dy: number) => {
  pointer(from, 'pointerdown', 100);
  pointer(from, 'pointermove', 100 + dy / 2);
  pointer(from, 'pointermove', 100 + dy);
  pointer(from, 'pointerup', 100 + dy);
};

describe("the phone's agent sheet", () => {
  it('stands on a history entry of its own, and Back closes it without leaving the page', async () => {
    const onClose = vi.fn();
    const before = location.href;
    open(onClose);
    expect(onEntry()).toBe(true);
    expect(location.href).toBe(before);
    const back = popped();
    history.back();
    await act(() => back);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onEntry()).toBe(false);
  });

  it('takes its entry back off when it closes another way, so the next Back leaves the page as before', async () => {
    open(vi.fn());
    expect(onEntry()).toBe(true);
    const back = popped();
    act(() => root.render(<></>));
    await act(() => back);
    expect(onEntry()).toBe(false);
  });

  it('pushes one entry however often it mounts (StrictMode), and a remount keeps it', async () => {
    const push = vi.spyOn(history, 'pushState');
    const back = vi.spyOn(history, 'back');
    open(vi.fn(), true);
    open(vi.fn(), true);
    await settled();
    expect(push).toHaveBeenCalledTimes(1);
    expect(back).not.toHaveBeenCalled();
    expect(onEntry()).toBe(true);
    push.mockRestore();
    back.mockRestore();
  });

  // t-12015 (agent-272's note 2): Back from a page an action of the sheet opened steps over the closed sheet's entry; Forward must not be sent back.
  it('lets Forward reach a page an action of the sheet opened, after Back from it stepped over the closed sheet', async () => {
    location.hash = '#/fwd-list';
    await settled();
    const close = () => act(() => root.render(<></>));
    open(() => {});
    location.hash = '#/fwd-page';
    await settled();
    close();
    await settled();
    expect(location.hash).toBe('#/fwd-page');
    history.back();
    await settled();
    await settled();
    expect(location.hash).toBe('#/fwd-list');
    expect(onEntry()).toBe(false);
    history.forward();
    await settled();
    await settled();
    expect(location.hash).toBe('#/fwd-page');
    expect(onEntry()).toBe(false);
    history.back();
    await settled();
    await settled();
    expect(location.hash).toBe('#/fwd-list');
    expect(onEntry()).toBe(false);
  });

  it('lets Forward reach that page after a jump that skipped the sheet entry', async () => {
    location.hash = '#/jump-list';
    await settled();
    open(() => {});
    location.hash = '#/jump-page';
    await settled();
    act(() => root.render(<></>));
    await settled();
    history.go(-2);
    await settled();
    await settled();
    expect(location.hash).toBe('#/jump-list');
    history.forward();
    await settled();
    await settled();
    expect(location.hash).toBe('#/jump-page');
  });

  it('keeps Forward onto the entry of a sheet that closed on its own where it was, with nothing new to show', async () => {
    location.hash = '#/own-list';
    await settled();
    open(() => {});
    act(() => root.render(<></>));
    await settled();
    expect(onEntry()).toBe(false);
    history.forward();
    await settled();
    await settled();
    expect(location.hash).toBe('#/own-list');
    expect(onEntry()).toBe(false);
  });

  it('closes on a swipe down from the grab or the head, and a short drag springs back', () => {
    const onClose = vi.fn();
    open(onClose);
    const grab = sheet().querySelector('.menu-sheet__grab') as Element;
    drag(grab, SHEET_SWIPE_CLOSE - 20);
    expect(onClose).not.toHaveBeenCalled();
    expect(sheet().style.transform).toBe('');
    drag(grab, SHEET_SWIPE_CLOSE + 10);
    expect(onClose).toHaveBeenCalledTimes(1);
    drag(sheet().querySelector('.ide-card-back-head button') as Element, SHEET_SWIPE_CLOSE + 10);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('follows the finger while it drags, and only downward', () => {
    open(vi.fn());
    const grab = sheet().querySelector('.menu-sheet__grab') as Element;
    pointer(grab, 'pointerdown', 100);
    pointer(grab, 'pointermove', 130);
    expect(sheet().style.transform).toBe('translateY(30px)');
    pointer(grab, 'pointermove', 60);
    expect(sheet().style.transform).toBe('');
    pointer(grab, 'pointercancel', 60);
  });

  it('does not drag from the rest of the sheet, where the list scrolls', () => {
    const onClose = vi.fn();
    act(() => root.render(<AgentSheet agent={agent} onClose={onClose}><ul><li data-row>row</li></ul></AgentSheet>));
    drag(sheet().querySelector('[data-row]') as Element, SHEET_SWIPE_CLOSE + 40);
    expect(onClose).not.toHaveBeenCalled();
    expect(sheet().style.transform).toBe('');
  });
});
