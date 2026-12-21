// @vitest-environment jsdom
// A file dropped on a chat in the desktop app (net/desktopDrop.ts): the quoted path goes into the message box and is not sent; a chat of
// another machine says so; a closed chat takes no drop.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { handleDrop, type ReadDropped } from '../net/desktopDrop';
import { ComposerImagesContext, type ComposerImages } from '../terminal/paneImages';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); empty = { connect(on) { on([], true); return { close() {} }; } }; });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'mac/agent-1', name: 'a', accent: '#fff', machine: 'Mac', machineId: 'mac', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
// A fresh conversation for each test: one source is one window connection, which keeps an agent's unsent draft (t-11898).
let empty: ChatSource;
const call = (local: string | null, paths = ['/Users/p/My File.txt']) => ({ paths, left_out: 0, x: 1, y: 1, width: 100, local, windows: false });
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;

describe('a file dropped on a chat', () => {
  it("of this machine's agent goes into the message box, quoted, and is not sent", () => {
    const send = vi.fn(async () => ({ ok: true as const }));
    act(() => root.render(<PromptBox agent={agent()} source={empty} send={send} />));
    let result = '';
    act(() => { result = handleDrop(call('mac'), () => box(), 100); });
    expect(result).toBe('pasted');
    expect(box().value).toBe(`"/Users/p/My File.txt" `);
    act(() => { handleDrop(call('mac', ['/tmp/b.txt']), () => box(), 100); });
    expect(box().value).toBe(`"/Users/p/My File.txt" /tmp/b.txt `);
    expect(send).not.toHaveBeenCalled();
    expect(host.querySelector('[data-drop-note]')).toBeNull();
  });

  it('of another machine gets a note, and the box stays as it was', () => {
    act(() => root.render(<PromptBox agent={agent()} source={empty} send={async () => ({ ok: true as const })} />));
    act(() => { handleDrop(call('laptop'), () => box(), 100); });
    expect(box().value).toBe('');
    expect(host.querySelector('[data-drop-note]')?.textContent).toBe(t('drop-elsewhere'));
  });

  it('that is closed takes no drop', () => {
    act(() => root.render(<PromptBox agent={agent({ closed: true })} source={empty} send={async () => ({ ok: true as const })} />));
    let result = '';
    act(() => { result = handleDrop(call('mac'), () => host.firstElementChild, 100); });
    expect(result).toBe('none');
  });
});

// t-11708: images dropped in the desktop app on the chat of another machine's agent whose composer takes images: the shell hands over each
// image's bytes (t-11721's read_dropped_image) and they wait in the composer like picked ones; a file the shell refuses is said in words.
describe('images dropped on a chat of another machine', () => {
  const target: ComposerImages = { node: 'mac', agentId: 'agent-1', machine: 'Mac', send: vi.fn() };
  const show = (lookup: ComposerImages | undefined) => act(() => root.render(
    <ComposerImagesContext.Provider value={() => lookup}>
      <PromptBox agent={agent()} source={empty} send={async () => ({ ok: true as const })} />
    </ComposerImagesContext.Provider>));
  // The composer loads this on first use; on a loaded machine that took longer than `settle` waits.
  beforeAll(async () => { await import('../net/attachImage'); });
  const settle = () => act(async () => { for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0)); });
  // index 0: a GIF's bytes; index 1: a file the shell says is no image.
  const read: ReadDropped = async (_id, index) => { if (index === 0) return new TextEncoder().encode('GIF89a'); throw new Error('drop.not_image'); };
  const thumbs = () => host.querySelectorAll('[data-composer-image]').length;
  const images = (local: string | null, paths: string[]) => ({ ...call(local, paths), drop_id: 'drop-1' });

  it('wait in the composer, and a file that is no image is said in words; nothing goes into the box', async () => {
    show(target);
    let result = '';
    act(() => { result = handleDrop(images('laptop', ['/Users/p/screen.gif', '/Users/p/notes.txt']), () => box(), 100, read); });
    expect(result).toBe('images');
    await settle();
    expect(thumbs()).toBe(1);
    expect(host.querySelector('[data-composer-image]')?.getAttribute('title')).toBe('screen.gif');
    expect(host.querySelector('[data-composer-images-note]')?.textContent).toBe(t('image-refused-type'));
    expect(box().value).toBe('');
  });

  it("never land in another agent's box when the chat changed while they were read (agent-249's M1)", async () => {
    let hand!: () => void;
    const held: ReadDropped = (_id, _index) => new Promise((resolve) => { hand = () => resolve(new TextEncoder().encode('GIF89a')); });
    const draw = (id: string) => act(() => root.render(
      <ComposerImagesContext.Provider value={(a) => ({ ...target, agentId: a.id.split('/')[1] ?? a.id })}>
        <PromptBox agent={agent({ id })} source={empty} send={async () => ({ ok: true as const })} />
      </ComposerImagesContext.Provider>));
    draw('mac/agent-1');
    act(() => { handleDrop(images('laptop', ['/Users/p/screen.gif']), () => box(), 100, held); });
    draw('mac/agent-2');
    await act(async () => { hand(); });
    await settle();
    expect(thumbs()).toBe(0);
    draw('mac/agent-1');
    await settle();
    expect(thumbs()).toBe(0);
  });

  it("on this machine's chat still put the paths in the box, as before", async () => {
    show(target);
    act(() => { handleDrop(images('mac', ['/Users/p/screen.gif']), () => box(), 100, read); });
    await settle();
    expect(box().value).toBe('/Users/p/screen.gif ');
    expect(thumbs()).toBe(0);
  });

  it("keep today's note on a chat whose composer takes no images", async () => {
    show(undefined);
    let result = '';
    act(() => { result = handleDrop(images('laptop', ['/Users/p/screen.gif']), () => box(), 100, read); });
    expect(result).toBe('elsewhere');
    await settle();
    expect(host.querySelector('[data-drop-note]')?.textContent).toBe(t('drop-elsewhere'));
  });
});
