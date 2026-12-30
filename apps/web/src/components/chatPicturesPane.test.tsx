// @vitest-environment jsdom
// ADR-0199 Amendment C: a conversation's pictures wherever its entries are drawn (the live log, History, the earlier messages), and what
// the conversation keeps when its machine goes away or begins to offer them.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { forgetPictures } from '../net/chatPictures';
import { PromptBox } from './PromptBox';

vi.mock('../net/viewImage', () => ({ sentPicture: async (bytes: Uint8Array, type: string) => ({ small: `data:${type};base64,AA==`, width: 4, height: 3, large: { bytes, type } }) }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en'); forgetPictures();
  // Everything is in view.
  vi.stubGlobal('IntersectionObserver', class { constructor(private cb: (e: { isIntersecting: boolean }[]) => void) {} observe() { this.cb([{ isIntersecting: true }]); } disconnect() {} unobserve() {} });
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; vi.unstubAllGlobals(); });

const agent: AgentTileModel = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false, chatPictures: true };
const said = (n: number): ChatLine => ({ id: n, atMs: 0, role: 'user', kind: 'text', text: `look ${n}`, path: '', images: [{ id: n.toString(16).padStart(2, '0').repeat(16), mime: 'image/png', size: 3 }] });
function pane(lines: ChatLine[], earlier?: ChatLine[]) {
  const asked: number[] = [];
  const source: ChatSource = {
    connect(on) { on(lines, true); return { close() {} }; },
    pictures: { key: 'n/a', read: async (id) => { asked.push(id[0]!); return { mime: 'image/png', size: 3, total: 1, data: new Uint8Array(3) }; } },
    ...(earlier ? { earlier: async () => ({ lines: earlier, more: false }) } : {}),
  } as ChatSource;
  return { source, asked };
}
const settle = () => act(async () => { for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0)); });
const kinds = (within: ParentNode = document) => [...within.querySelectorAll('[data-chat-image]')].map((e) => e.getAttribute('data-chat-image'));

describe('a picture this window did not send', () => {
  it('is drawn in the conversation and in its History, and read once', async () => {
    const { source, asked } = pane([said(1)]);
    act(() => root.render(<PromptBox agent={agent} send={async () => true} source={source} />));
    await settle();
    expect(kinds(host)).toEqual(['picture']);
    act(() => (host.querySelector('button[aria-label="History"]') as HTMLElement).click());
    await settle();
    expect(kinds(document.querySelector('[role=dialog]')!)).toEqual(['picture']);
    expect(asked).toEqual([1]);
  });

  it('is not asked for where the machine keeps none, and the draft and its focus stay when it begins to', async () => {
    const { source, asked } = pane([said(1)]);
    const draw = (chatPictures: boolean) => act(() => root.render(<PromptBox agent={{ ...agent, chatPictures }} send={async () => true} source={source} />));
    draw(false);
    await settle();
    expect([kinds(), asked]).toEqual([['tile'], []]);
    const box = host.querySelector('textarea')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box, 'half a sentence');
      box.dispatchEvent(new Event('input', { bubbles: true }));
      box.focus();
    });
    draw(true);
    await settle();
    expect(kinds()).toEqual(['picture']);
    expect(host.querySelector('textarea')).toBe(box);
    expect([box.value, document.activeElement === box]).toEqual(['half a sentence', true]);
  });

  it('stays drawn while the machine is away; one not read yet is asked for only once it is back', async () => {
    const { source, asked } = pane([said(1)]);
    const draw = (s: ChatSource, machineAway: boolean) => act(() => root.render(<PromptBox agent={agent} send={async () => true} source={s} machineAway={machineAway} />));
    draw(source, false);
    await settle();
    draw(source, true);
    await settle();
    expect([kinds(), asked]).toEqual([['picture'], [1]]);
    const other = pane([said(1), said(2)]);
    draw(other.source, true);
    await settle();
    expect([kinds(), other.asked]).toEqual([['picture', 'tile'], []]);
    // Its box has its size already, so nothing moves when it comes.
    expect(host.querySelectorAll('[data-chat-image-read]')).toHaveLength(2);
    draw(other.source, false);
    await settle();
    expect([kinds(), other.asked]).toEqual([['picture', 'picture'], [2]]);
  });

  it('that is large can be pressed only while the machine is there, and says so', async () => {
    const line = said(1);
    const { source, asked } = pane([{ ...line, images: [{ ...line.images![0]!, size: 3 * 1024 * 1024 }] }]);
    const draw = (machineAway: boolean) => act(() => root.render(<PromptBox agent={agent} send={async () => true} source={source} machineAway={machineAway} />));
    draw(true);
    await settle();
    const button = host.querySelector<HTMLElement>('[data-show]')!;
    expect([button.getAttribute('aria-disabled'), button.getAttribute('aria-label'), button.textContent]).toEqual(['true', 'PNG image, 3.0 MB. Machine away', 'Machine away']);
    act(() => button.click());
    await settle();
    draw(false);
    await settle();
    expect(host.querySelector('[data-show]')).toBe(button);
    expect([button.getAttribute('aria-disabled'), button.textContent, asked]).toEqual([null, 'Show, 3.0 MB', []]);
  });

  it('shown in the conversation and in History comes to the conversation also when History closes before it does', async () => {
    let free = () => {};
    const wait = new Promise<void>((r) => { free = r; });
    const { source, asked } = pane([said(1), said(2)]);
    const read = source.pictures!.read;
    source.pictures!.read = async (id, index) => { if (id[0] === 1) await wait; return read(id, index); };
    act(() => root.render(<PromptBox agent={agent} send={async () => true} source={source} />));
    await settle();
    act(() => (host.querySelector('button[aria-label="History"]') as HTMLElement).click());
    await settle();
    // It stands at the newest message, whose picture still waits its turn.
    expect(kinds(document.querySelector('[role=dialog]')!)).toEqual(['tile']);
    act(() => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
    await settle();
    expect(document.querySelector('[role=dialog]')).toBeNull();
    free();
    await settle();
    expect([kinds(host), asked]).toEqual([['picture', 'picture'], [1, 2]]);
  });

  it('keeps the keyboard on its box from the press until it is there, does not come, or is gone', async () => {
    const line = said(1);
    const { source } = pane([{ ...line, images: [{ ...line.images![0]!, size: 600 * 1024 }] }]);
    let answer: { ok: (p: object) => void; no: (e: unknown) => void } | undefined;
    source.pictures!.read = () => new Promise((ok, no) => { answer = { ok, no }; });
    act(() => root.render(<PromptBox agent={agent} send={async () => true} source={source} />));
    await settle();
    const button = host.querySelector<HTMLElement>('[data-show]')!;
    const now = () => [document.activeElement === button, button.isConnected, button.getAttribute('aria-disabled'), button.getAttribute('aria-busy'), button.getAttribute('aria-label')];
    const press = async () => { act(() => { button.focus(); button.click(); }); await settle(); };
    await press();
    expect(now()).toEqual([true, true, 'true', 'true', 'PNG image, 600 KB']);
    act(() => answer!.no(Object.assign(new Error('x'), { code: 'node.timeout' })));
    await settle();
    expect(now()).toEqual([true, true, null, null, 'The image could not be loaded. Show PNG image, 600 KB']);
    await press();
    const part = (index: number) => ({ mime: 'image/png', size: 600 * 1024, total: 2, data: new Uint8Array(index ? 88 * 1024 : 512 * 1024) });
    act(() => answer!.ok(part(0)));
    await settle();
    act(() => answer!.ok(part(1)));
    await settle();
    expect(now()).toEqual([true, true, null, null, 'Open PNG image, 600 KB']);
    act(() => forgetPictures());
    await press();
    act(() => answer!.no(Object.assign(new Error('x'), { code: 'attach.unknown' })));
    await settle();
    expect(now()).toEqual([true, true, 'true', null, 'PNG image, 600 KB. This image is no longer kept.']);
  });

  it('that is small and did not come keeps the keyboard on its button while the machine goes away and comes back', async () => {
    const { source } = pane([said(1)]);
    let answer: { ok: (p: object) => void; no: (e: unknown) => void } | undefined;
    source.pictures!.read = () => new Promise((ok, no) => { answer = { ok, no }; });
    const draw = (machineAway: boolean) => act(() => root.render(<PromptBox agent={agent} send={async () => true} source={source} machineAway={machineAway} />));
    draw(false);
    await settle();
    act(() => answer!.no(Object.assign(new Error('x'), { code: 'node.timeout' })));
    await settle();
    const button = host.querySelector<HTMLElement>('[data-show]')!;
    act(() => button.focus());
    const now = () => [document.activeElement === button, button.isConnected, button.getAttribute('aria-disabled'), button.getAttribute('aria-label')];
    expect(now()).toEqual([true, true, null, 'The image could not be loaded. Show PNG image, 3 B']);
    draw(true);
    await settle();
    expect(now()).toEqual([true, true, 'true', 'PNG image, 3 B. Machine away']);
    // Back: it is asked for by itself, and the same button shows it.
    draw(false);
    await settle();
    expect(now()).toEqual([true, true, 'true', 'PNG image, 3 B']);
    act(() => answer!.ok({ mime: 'image/png', size: 3, total: 1, data: new Uint8Array(3) }));
    await settle();
    expect(now()).toEqual([true, true, null, 'Open PNG image, 3 B']);
  });
});
