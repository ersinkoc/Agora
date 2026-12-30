// @vitest-environment jsdom
// t-16000: the pictures of a sent message, in its bubble and opened large.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { addPicture, forgetSent, idHex, rememberSent } from '../net/sentImages';
import type { ChatImageLine } from '../net/chat';
import { forgetPictures } from '../net/chatPictures';
import { PictureSourceContext, SentImages } from './ChatImages';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
// Loaded here first, so a busy run's slow import never outlasts a test's wait.
beforeAll(async () => { await import('./ImageView'); });
beforeEach(() => { setLanguage('en'); forgetSent(); forgetPictures(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });

const id = (n: number) => Uint8Array.from({ length: 16 }, () => n);
const line = (n: number): ChatImageLine => ({ id: idHex(id(n)), mime: 'image/png', size: 245_760 });
const small = (n: number) => `data:image/webp;base64,AA${n}=`;
function send(n: number, name = `shot-${n}.png`) {
  rememberSent(id(n), { name, thumb: 'data:image/jpeg;base64,AA' });
  addPicture(id(n), { small: small(n), width: 800, height: 600, large: { bytes: Uint8Array.of(n), type: 'image/png' } });
}
const kinds = () => [...host.querySelectorAll('[data-chat-image]')].map((e) => e.getAttribute('data-chat-image'));
const opens = () => [...host.querySelectorAll<HTMLButtonElement>('.chat-images__open')];
const view = () => document.querySelector<HTMLElement>('[data-image-view]');
const place = () => view()?.querySelector('[data-image-place]')?.textContent;
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0)); });
const press = async (button: Element) => { act(() => { (button as HTMLElement).focus(); (button as HTMLElement).click(); }); await settle(); };
const key = async (name: string) => { act(() => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true })); }); await settle(); };
const named = (label: string) => view()!.querySelector(`[aria-label="${label}"]`)!;

describe('the pictures of a sent message', () => {
  it('draws the picture in place of its thumbnail as soon as it is there, and a tile for one this window did not send', () => {
    rememberSent(id(1), { name: 'plan.png', thumb: 'data:image/jpeg;base64,AA' });
    act(() => root.render(<SentImages images={[line(1), line(2)]} />));
    expect(kinds()).toEqual(['thumb', 'tile']);
    act(() => send(1, 'plan.png'));
    expect(kinds()).toEqual(['picture', 'tile']);
    expect(opens()).toHaveLength(1);
    expect(opens()[0]!.getAttribute('aria-label')).toBe('Open PNG image, 240 KB');
    expect(opens()[0]!.querySelector('img')?.getAttribute('src')).toBe(small(1));
    act(() => forgetSent());
    expect(kinds()).toEqual(['tile', 'tile']);
  });

  it('opens large on a press, closes with Escape, and gives the keyboard back to the picture', async () => {
    send(1);
    act(() => root.render(<SentImages images={[line(1)]} />));
    await press(opens()[0]!);
    expect(view()?.querySelector('h2')?.textContent).toBe('shot-1.png');
    expect(view()?.querySelector('img')?.getAttribute('alt')).toBe('PNG image, 240 KB');
    await vi.waitFor(() => expect(view()?.querySelector('img')?.getAttribute('src')).toBe('data:image/png;base64,AQ=='));
    // One picture has nothing to go to.
    expect(place()).toBeUndefined();
    await key('Escape');
    expect(view()).toBeNull();
    expect(document.activeElement).toBe(opens()[0]);
  });

  it('gives the keyboard back to the picture also where a mouse press focuses no button (WebKit)', async () => {
    send(1);
    act(() => root.render(<SentImages images={[line(1)]} />));
    act(() => opens()[0]!.click());
    await settle();
    expect(view()).not.toBeNull();
    await key('Escape');
    expect(document.activeElement).toBe(opens()[0]);
  });

  it('goes through the pictures of the message with the arrow keys and the buttons, past a tile, and stops at the ends', async () => {
    send(1); send(3);
    act(() => root.render(<SentImages images={[line(1), line(2), line(3)]} />));
    await press(opens()[1]!);
    expect(place()).toBe('2 of 2');
    await key('ArrowRight');
    expect(place()).toBe('2 of 2');
    await key('ArrowLeft');
    expect([place(), view()?.querySelector('h2')?.textContent]).toEqual(['1 of 2', 'shot-1.png']);
    await key('ArrowLeft');
    expect(place()).toBe('1 of 2');
    await press(named('Next image'));
    expect(place()).toBe('2 of 2');
    await press(named('Close'));
    expect(view()).toBeNull();
  });

  it('saves the large copy under its own name, and offers nothing to save once that copy is gone', async () => {
    const saved: { name: string; bytes: number }[] = [];
    URL.createObjectURL = vi.fn((b: Blob) => { saved.push({ name: '', bytes: b.size }); return 'blob:x'; }) as typeof URL.createObjectURL;
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saved.at(-1)!.name = this.download; });
    send(1, 'my plan.png');
    act(() => root.render(<SentImages images={[line(1)]} />));
    await press(opens()[0]!);
    await press(view()!.querySelector('[data-image-save]')!);
    expect(saved).toEqual([{ name: 'my plan.png', bytes: 1 }]);
    await press(named('Close'));
    act(() => addPicture(id(1), { small: small(1), width: 8, height: 6 }));
    await press(opens()[0]!);
    expect(view()?.querySelector('img')?.getAttribute('src')).toBe(small(1));
    expect(view()!.querySelector('[data-image-save]')).toBeNull();
  });

  it('kept on the machine of the agent come once they are in view, and the others wait for a press or say why they are missing', async () => {
    let see = (_: boolean) => {};
    vi.stubGlobal('IntersectionObserver', class { constructor(cb: (e: { isIntersecting: boolean }[]) => void) { see = (on) => cb([{ isIntersecting: on }]); } observe() {} disconnect() {} });
    vi.stubGlobal('createImageBitmap', undefined);
    const asked: number[] = [];
    const read = async (attachmentId: Uint8Array) => { asked.push(attachmentId[0]!); throw Object.assign(new Error('x'), { code: attachmentId[0] === 1 ? 'attach.unknown' : 'node.offline' }); };
    const big = { ...line(3), size: 3 * 1024 * 1024 };
    const draw = () => act(() => root.render(<PictureSourceContext.Provider value={{ key: 'n/a', read }}><SentImages images={[line(1), line(2), big]} /></PictureSourceContext.Provider>));
    draw();
    expect(asked).toEqual([]);
    // Each has its box before it comes.
    expect(host.querySelectorAll('[data-chat-image-read]')).toHaveLength(3);
    const buttons = () => opens().map((b) => b.getAttribute('aria-label'));
    expect(buttons()).toEqual(['Show PNG image, 3.0 MB']);
    act(() => see(true));
    await settle();
    expect(asked).toEqual([1, 2]);
    expect(host.querySelector('[data-chat-image-state="gone"] [role=img]')?.getAttribute('aria-label')).toBe('PNG image, 240 KB. This image is no longer kept.');
    expect(buttons()).toEqual(['The image could not be loaded. Show PNG image, 240 KB', 'Show PNG image, 3.0 MB']);
    await press(opens()[1]!);
    expect(asked).toEqual([1, 2, 3]);
    vi.unstubAllGlobals();
  });

  it('closes when the session ends under it', async () => {
    send(1);
    act(() => root.render(<SentImages images={[line(1)]} />));
    await press(opens()[0]!);
    act(() => forgetSent());
    await settle();
    expect(view()).toBeNull();
  });
});
