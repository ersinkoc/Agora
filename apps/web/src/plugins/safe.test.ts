// Safe mode's key (ADR-0114 decision 4) from a plugin's frame (t-2922): the window reopens in safe mode only with the person's own key
// press behind the frame's word and while the keyboard is in that frame or on nothing of the window's.
import { describe, expect, it } from 'vitest';
import { isSafe, isSafeKey, safeAddress, safeKeyFromFrame } from './safe';

const win = (active: boolean | undefined) => {
  const went: string[] = [];
  const w = {
    navigator: active === undefined ? {} : { userActivation: { isActive: active, hasBeenActive: active } },
    location: { href: 'https://hub.example/#/demo', assign: (u: string) => { went.push(u); } },
  } as unknown as Window;
  return { w, went };
};

describe('safe mode', () => {
  it('is the key by its place, and the address', () => {
    expect(isSafeKey({ code: 'KeyS', ctrlKey: true, metaKey: false, altKey: true, shiftKey: true })).toBe(true);
    expect(isSafeKey({ code: 'KeyS', ctrlKey: false, metaKey: true, altKey: true, shiftKey: true })).toBe(true);
    expect(isSafeKey({ code: 'KeyS', ctrlKey: true, metaKey: false, altKey: false, shiftKey: true })).toBe(false);
    expect(isSafe(new URL(safeAddress('https://hub.example/#/demo')).search)).toBe(true);
  });

  it('takes the frame\'s word only with the person\'s activation and while the frame or nothing holds the keyboard', () => {
    const yes = win(true);
    expect(safeKeyFromFrame(true, yes.w)).toBe(true);
    expect(yes.went).toEqual(['https://hub.example/?safe#/demo']);
    // A plugin that sends it by itself: no activation.
    const none = win(false);
    expect(safeKeyFromFrame(true, none.w)).toBe(false);
    expect(none.went).toEqual([]);
    // Right after a click on one of the window's own controls: activation, but the keyboard is there, not in the frame.
    const control = win(true);
    expect(safeKeyFromFrame(false, control.w)).toBe(false);
    expect(control.went).toEqual([]);
    // A browser that cannot say: nothing.
    const old = win(undefined);
    expect(safeKeyFromFrame(true, old.w)).toBe(false);
    expect(old.went).toEqual([]);
  });
});
