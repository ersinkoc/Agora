// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { copyRefused } from '../net/copyRefused';
import { savedFile } from '../net/desktopSaved';
import { CopyRefusedNotice } from './CopyRefusedNotice';
import { SavedNotice } from './SavedNotice';
import { PhoneNoticesProvider, PhoneNoticeSpace, WindowNotices } from './PhoneNotices';
import { useAnswerGuard, type AnswerGuard } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement, root: ReturnType<typeof createRoot>, height: number, viewportHeight: number, guard: AnswerGuard;
let resizes: Set<() => void>;
function Requests() { guard = useAnswerGuard(['r1'], () => 'same request'); return <button onClick={() => guard.answer('r1', () => {})}>Allow</button>; }
function Fixture({ phone = true, inner = false, frame = true, footer = true }: { phone?: boolean; inner?: boolean; frame?: boolean; footer?: boolean }) {
  return <PhoneNoticesProvider phone={phone}>
    {frame && <div className="phone"><main><Requests /><div data-inner>{inner && <PhoneNoticeSpace priority={1} />}<input aria-label="Draft" /></div></main>
      <PhoneNoticeSpace legacy />{footer && <div data-footer className="phone__foot" />}</div>}
    <WindowNotices><CopyRefusedNotice /><SavedNotice /></WindowNotices>
  </PhoneNoticesProvider>;
}
const settle = async () => { for (let i = 0; i < 3; i++) await act(async () => { await Promise.resolve(); }); };
const resize = async () => { await act(async () => { for (const run of [...resizes]) run(); }); await settle(); };
const nextFrame = async () => { await act(async () => { vi.advanceTimersToNextFrame(); }); await settle(); };
beforeEach(() => {
  vi.useFakeTimers(); height = 0; viewportHeight = 844; resizes = new Set();
  vi.stubGlobal('ResizeObserver', class {
    private readonly run: () => void;
    constructor(callback: ResizeObserverCallback) { this.run = () => callback([], this as unknown as ResizeObserver); resizes.add(this.run); }
    observe() {} unobserve() {} disconnect() { resizes.delete(this.run); }
  });
  const original = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains('phone')) return new DOMRect(0, 0, 390, viewportHeight);
    if (this.classList.contains('window-notices')) return new DOMRect(Number.parseFloat(this.style.left) || 16,
      Number.parseFloat(this.style.top) || 56, Number.parseFloat(this.style.width) || 358, Math.min(height, Number.parseFloat(this.style.maxHeight) || Infinity));
    if (this.hasAttribute('data-phone-update-slot')) {
      const reserved = Number.parseFloat(this.style.getPropertyValue('--phone-notice-height')) || 0;
      return new DOMRect(0, viewportHeight - (this.parentElement?.hasAttribute('data-inner') ? 140 : this.closest('.phone')?.querySelector('[data-footer]') ? 60 : 0) - reserved, 390, reserved);
    }
    return original.call(this);
  });
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
  act(() => root.render(<Fixture />));
});
afterEach(() => {
  act(() => root.unmount()); host.remove(); copyRefused.close(); savedFile.close();
  vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); document.getSelection()?.removeAllRanges();
});

it('keeps copied text selected and its DOM/focus across layout and phone/desktop changes', async () => {
  height = 80; act(() => copyRefused.show('laptop')); await settle();
  const box = host.querySelector('.window-notices'), code = host.querySelector('[data-copy-refused] code');
  expect(document.activeElement).toBe(code); expect(document.getSelection()?.toString()).toBe('laptop');
  viewportHeight = 360; await resize();
  act(() => root.render(<Fixture phone={false} />)); await settle();
  expect(box?.classList.contains('window-notices--phone')).toBe(false);
  act(() => root.render(<Fixture inner />)); await settle();
  expect(host.querySelector('.window-notices')).toBe(box);
  expect(host.querySelector('[data-copy-refused] code')).toBe(code);
  expect(document.activeElement).toBe(code); expect(document.getSelection()?.toString()).toBe('laptop');
});

it('keeps a notice visible without a loaded phone frame, then docks the same selected text without losing focus', async () => {
  act(() => root.render(<Fixture frame={false} />));
  height = 80; act(() => copyRefused.show('laptop')); await settle();
  const box = host.querySelector<HTMLElement>('.window-notices')!, code = host.querySelector('[data-copy-refused] code');
  expect(box.classList.contains('window-notices--waiting')).toBe(false);
  expect(document.activeElement).toBe(code); expect(document.getSelection()?.toString()).toBe('laptop');
  act(() => root.render(<Fixture />)); await settle();
  expect(box.classList.contains('window-notices--phone')).toBe(true);
  expect(host.querySelector('[data-copy-refused] code')).toBe(code);
  expect(document.activeElement).toBe(code); expect(document.getSelection()?.toString()).toBe('laptop');
});

it('reserves one combined bounded space and keeps the composer slot ahead of the frame slot', async () => {
  act(() => root.render(<Fixture inner />)); height = 500;
  act(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })); await settle();
  const box = host.querySelector<HTMLElement>('.window-notices')!, slots = host.querySelectorAll<HTMLElement>('[data-phone-update-slot]');
  expect(box.style.maxHeight).toBe(`${844 * .35}px`);
  expect(slots[0]!.style.getPropertyValue('--phone-notice-height')).toBe('296px');
  expect(slots[1]!.style.getPropertyValue('--phone-notice-height')).toBe('');
  viewportHeight = 360; await resize(); await nextFrame();
  expect(Number.parseFloat(box.style.maxHeight)).toBeCloseTo(126);
  expect(slots[0]!.style.getPropertyValue('--phone-notice-height')).toBe('126px');
});

it('leaves a typing field, its draft and selection alone when another notice arrives', async () => {
  const input = host.querySelector('input')!; input.value = 'unsent draft'; input.focus(); input.setSelectionRange(2, 6);
  height = 80; act(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })); await settle();
  expect(document.activeElement).toBe(input); expect(input.value).toBe('unsent draft');
  expect([input.selectionStart, input.selectionEnd]).toEqual([2, 6]);
  expect(host.querySelector<HTMLElement>('[data-phone-update-slot]')!.style.getPropertyValue('--phone-notice-height')).toBe('80px');
});

it('follows a dock that arrives and leaves without a new notice, restarting dwell and restoring the bottom inset', async () => {
  act(() => root.render(<Fixture footer={false} />));
  height = 80; act(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })); await settle();
  const box = host.querySelector<HTMLElement>('.window-notices')!, slot = host.querySelector('[data-phone-notice-space]')!;
  expect(box.style.top).toBe('764px'); expect(slot.hasAttribute('data-phone-notice-bottom')).toBe(true);
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
  act(() => root.render(<Fixture />)); await settle();
  expect(box.style.top).toBe('704px'); expect(slot.hasAttribute('data-phone-notice-bottom')).toBe(false);
  expect(guard.canAnswer('r1')).toBe(false);
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
  act(() => root.render(<Fixture footer={false} />)); await settle();
  expect(box.style.top).toBe('764px'); expect(slot.hasAttribute('data-phone-notice-bottom')).toBe(true);
  expect(guard.canAnswer('r1')).toBe(false);
});

it('restarts request dwell for actual notice insertion and removal, not just for a changed request key', async () => {
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
  height = 80; act(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })); await settle();
  expect(guard.canAnswer('r1')).toBe(false);
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
  height = 0; act(() => savedFile.close()); await settle();
  expect(guard.canAnswer('r1')).toBe(false);
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
});

it('gives its box no new size inside the observer call, yet takes ready answers back there', async () => {
  height = 80; act(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })); await settle();
  const box = host.querySelector<HTMLElement>('.window-notices')!;
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); }); expect(guard.canAnswer('r1')).toBe(true);
  const before = [box.style.width, box.style.maxHeight];
  viewportHeight = 360; await resize();
  expect([box.style.width, box.style.maxHeight]).toEqual(before);
  expect(box.style.top).toBe('220px'); expect(guard.canAnswer('r1')).toBe(false);
  await nextFrame();
  expect(Number.parseFloat(box.style.maxHeight)).toBeCloseTo(126);
});
