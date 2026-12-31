// @vitest-environment jsdom
// ADR-0199 step 2b (t-11708, docs/ux/image-paste.md section 5): images in a chat agent's composer go with the next message.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { draftImages, readDraftImages } from './draftImages';
import { clearReloadDrafts, leftImagesNotKept, saveReloadDrafts, setDraftOwner } from '../net/reloadDrafts';
import { idHex, sentImage } from '../net/sentImages';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { ComposerImagesContext, type ComposerImages } from '../terminal/paneImages';
import { READ_LIMIT_MS } from './composerImages';
import { PromptBox } from './PromptBox';
import type { PromptResult } from './chatActions';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { AnswerHoldsProvider, useAnswerGuard, type AnswerGuard } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
// The composer loads the image code on the first image a person adds. Loaded here first, so a busy test run's slow first import never
// outlasts a test's settle (seen once under the full suite's load).
beforeAll(async () => { await import('../net/attachImage'); });
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); source = { connect(on) { on([], true); return { close() {} }; } }; });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n1/agent-4', name: 'gemini · teal', accent: '#fff', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
// A fresh conversation for each test: one source is one window connection, which keeps an agent's unsent draft (t-11898).
let source: ChatSource;
const GIF = new Uint8Array([0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 1, 0, 1, 0, 0, 0, 0]);
const gif = (name: string) => new File([GIF], name, { type: 'image/gif' });
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0)); });

// The machine: every chunk is the whole image, answered with the file it became.
function machine(fail?: () => unknown) {
  const send = vi.fn(async (_node: string, body: { agentAttach?: { attachmentId: Uint8Array } }) => {
    const f = fail?.();
    if (f) throw f;
    return { agentAttach: { attachmentId: body.agentAttach?.attachmentId, complete: true, path: '/data/attachments/agent-4/x.gif', name: 'x.gif' } };
  });
  const target: ComposerImages = { node: 'n1', agentId: 'agent-4', machine: 'laptop', send: send as unknown as ComposerImages['send'] };
  return { send, target };
}

function show(target: ComposerImages | 'machine' | 'kind' | undefined, prompt: (a: AgentTileModel, text: string, ids?: readonly Uint8Array[]) => Promise<boolean | PromptResult>, a = agent()) {
  act(() => root.render(<ComposerImagesContext.Provider value={() => target}><PromptBox agent={a} source={source} send={prompt} /></ComposerImagesContext.Provider>));
}
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;
const type = (v: string) => act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box(), v); box().dispatchEvent(new Event('input', { bubbles: true })); });
const thumbs = () => host.querySelectorAll('[data-composer-image]').length;
const note = () => host.querySelector('[data-composer-images-note]')?.textContent ?? '';
// Waits (up to 3 s, in act) until `done`: a loaded CI runner takes longer than a fixed number of ticks to read, check and draw an image
// (CI 50600182148 saw no thumbnail yet).
async function until(done: () => boolean) {
  for (let i = 0; i < 300 && !done(); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
}
async function pick(...files: File[]) {
  const input = host.querySelector<HTMLInputElement>('[data-composer-image-pick]') as HTMLInputElement;
  const before = `${thumbs()}|${note()}`;
  Object.defineProperty(input, 'files', { configurable: true, value: files });
  act(() => { input.dispatchEvent(new Event('change', { bubbles: true })); });
  await until(() => `${thumbs()}|${note()}` !== before);
  await settle();
}
async function submit() {
  act(() => { (host.querySelector('form') as HTMLFormElement).requestSubmit(); });
  await settle();
  await until(() => !/Sending/.test(note()));
  await settle();
}

describe('several files, some left out (t-13750)', () => {
  it('says how many were left out, which, and why, each reason once', async () => {
    const { target } = machine();
    show(target, vi.fn());
    const big = new File([new Uint8Array(9 * 1024 * 1024)], 'big.png', { type: 'image/png' });
    await pick(gif('a.gif'), new File(['hello'], 'notes.txt', { type: 'text/plain' }), big, new File(['x'], 'b.pdf', { type: 'application/pdf' }));
    await until(() => thumbs() === 1 && note() !== '');
    expect(thumbs()).toBe(1);
    expect(note()).toBe(`${t('image-left-out', { count: 3, names: 'notes.txt, big.png, b.pdf' })} ${t('image-refused-type')}`);
  });
  it('one file left out: the words as before', async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(gif('a.gif'), new File(['hello'], 'notes.txt', { type: 'text/plain' }));
    await until(() => note() !== '');
    expect(note()).toBe(t('image-refused-type'));
  });
});

describe("a chat composer's images", () => {
  it('offers images in the "+" menu only where the window has a target for the agent', () => {
    const add = () => {
      const plus = host.querySelector<HTMLElement>('[data-composer-more] button');
      act(() => plus?.click());
      const row = [...document.querySelectorAll('[role=menuitem]')].find((r) => r.textContent === 'Add images')?.getAttribute('aria-label');
      act(() => plus?.click());
      return row;
    };
    const { target } = machine();
    show(target, vi.fn());
    expect(add()).toBe('Add images (up to 6)');
    const input = host.querySelector<HTMLInputElement>('[data-composer-image-pick]');
    expect(input?.accept).toBe('image/png,image/jpeg,image/gif,image/webp');
    expect(input?.multiple).toBe(true);
    show(undefined, vi.fn());
    expect(add()).toBeUndefined();
    // A viewer's window (no send) and a closed agent: none, whatever the lookup says.
    act(() => root.render(<ComposerImagesContext.Provider value={() => target}><PromptBox agent={agent()} source={source} /></ComposerImagesContext.Provider>));
    expect(add()).toBeUndefined();
    show(target, vi.fn(), agent({ closed: true } as Partial<AgentTileModel>));
    expect(add()).toBeUndefined();
  });

  it('uploads each image, sends the message naming them, and then lets them go', async () => {
    const { send, target } = machine();
    const prompt = vi.fn(async () => ({ ok: true }));
    show(target, prompt);
    await pick(gif('a.gif'), gif('b.gif'));
    expect(thumbs()).toBe(2);
    expect(host.querySelector('[data-composer-image]')?.getAttribute('title')).toBe('a.gif');
    // Images alone are not a message: Send waits for words, and says so.
    expect(note()).toBe('Add a message to send with the images.');
    expect((host.querySelector('[data-send]') as HTMLButtonElement).disabled).toBe(true);
    type('what is in these?');
    await submit();
    expect(send).toHaveBeenCalledTimes(2);
    const ids = send.mock.calls.map((c) => (c[1] as { agentAttach: { attachmentId: Uint8Array; agentId: string } }).agentAttach);
    expect(ids.every((x) => x.agentId === 'agent-4' && x.attachmentId.length === 16)).toBe(true);
    expect(prompt).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/agent-4' }), 'what is in these?', ids.map((x) => x.attachmentId), expect.any(String));
    expect(thumbs()).toBe(0);
    // ADR-0199 Amendment A: the window remembers what it uploaded, by id, for the bubble of the message that carried it.
    expect(ids.map((x) => sentImage(idHex(x.attachmentId))?.name)).toEqual(['a.gif', 'b.gif']);
  });

  // ADR-0199 Amendment B: a machine that takes images with no words lets Send go with an image alone; words are still sent as typed.
  it('sends an image alone where the machine takes images with no words, and asks for words nowhere', async () => {
    const { send, target } = machine();
    const prompt = vi.fn(async () => ({ ok: true }));
    show({ ...target, wordless: true }, prompt);
    const go = () => host.querySelector('[data-send]') as HTMLButtonElement;
    expect(go().disabled).toBe(true);
    await pick(gif('a.gif'));
    expect(note()).toBe('');
    expect(go().disabled).toBe(false);
    type('   ');
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
    const id = (send.mock.calls[0]?.[1] as { agentAttach: { attachmentId: Uint8Array } }).agentAttach.attachmentId;
    // Spaces are no words: the message is the image, with empty text (the machine's rule counts bytes, so none are sent).
    expect(prompt).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/agent-4' }), '', [id], expect.any(String));
    expect(thumbs()).toBe(0);
    expect(go().disabled).toBe(true);
  });

  /** Adds files as a paste does, and does not wait until they are read. */
  const paste = (...files: File[]) => act(() => {
    box().dispatchEvent(Object.assign(new Event('paste', { bubbles: true, cancelable: true }), { clipboardData: { files, getData: () => '' } }));
  });
  const press = () => act(() => { box().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); });
  const sendButton = () => host.querySelector('[data-send]') as HTMLButtonElement;
  const bad = (name: string) => new File(['no picture'], name, { type: 'image/png' });
  /** A picture whose reading ends only when `go` is called. */
  const held = (name: string) => {
    const file = gif(name), slice = file.slice.bind(file);
    let go: () => void = () => {};
    const gate = new Promise<void>((r) => { go = r; });
    file.slice = (...a) => ({ arrayBuffer: () => gate.then(() => slice(...a).arrayBuffer()) }) as unknown as Blob;
    return { file, go: () => act(async () => { go(); await gate; }) };
  };
  /** As every page does it: another agent, or the same one again, has a new box. */
  const next = () => { act(() => root.unmount()); root = createRoot(host); };

  it('is not ready to send while a picture is being read, and says so; then the picture goes along (t-17782)', async () => {
    const { target } = machine();
    const prompt = vi.fn(async (_a: AgentTileModel, _text: string, _ids?: readonly Uint8Array[]) => ({ ok: true }));
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look at these');
    const b = held('b.gif');
    paste(b.file);
    expect(sendButton().disabled).toBe(true);
    expect(note()).toBe('Reading…');
    press();
    await settle();
    expect(prompt).not.toHaveBeenCalled();
    expect(box().value).toBe('look at these');
    await b.go();
    await until(() => !sendButton().disabled);
    // The press before it does nothing by itself later.
    expect(prompt).not.toHaveBeenCalled();
    expect(note()).toBe('');
    press();
    await until(() => prompt.mock.calls.length > 0);
    expect(prompt.mock.calls[0]?.[1]).toBe('look at these');
    expect(prompt.mock.calls[0]?.[2]).toHaveLength(2);
  });

  it('is not ready before the window has drawn that a picture is being read (t-17782)', async () => {
    const { target } = machine();
    const prompt = vi.fn(async () => ({ ok: true }));
    show(target, prompt);
    type('look at this');
    const b = held('b.gif');
    act(() => {
      box().dispatchEvent(Object.assign(new Event('paste', { bubbles: true, cancelable: true }), { clipboardData: { files: [b.file], getData: () => '' } }));
      box().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    });
    await settle();
    expect(prompt).not.toHaveBeenCalled();
    await b.go();
  });

  it('keeps why one add left a picture out when another one beside it was fine (t-17782)', async () => {
    const { target } = machine();
    show(target, vi.fn());
    const slow = held('slow.gif');
    paste(slow.file);
    paste(bad('bad.png'));
    paste(gif('good.gif'));
    await until(() => thumbs() === 1);
    await settle();
    // Still not ready: the first is being read.
    expect(note()).toBe('Reading…');
    await slow.go();
    await until(() => thumbs() === 2 && note() !== 'Reading…');
    expect(note()).toBe(t('image-refused-type'));
    // An add of its own afterwards starts with a clean note, as before.
    await pick(gif('later.gif'));
    await until(() => thumbs() === 3);
    expect(note()).not.toBe(t('image-refused-type'));
  });

  it('leaves out for good a picture whose reading does not end, or fails (t-17782)', async () => {
    const { target } = machine();
    const prompt = vi.fn(async (_a: AgentTileModel, _text: string, _ids?: readonly Uint8Array[]) => ({ ok: true }));
    show(target, prompt);
    type('look at this');
    const stuck = held('stuck.gif');
    vi.useFakeTimers();
    try {
      paste(stuck.file);
      await act(() => vi.advanceTimersByTimeAsync(READ_LIMIT_MS - 1000));
      expect(sendButton().disabled).toBe(true);
      await act(() => vi.advanceTimersByTimeAsync(2000));
    } finally { vi.useRealTimers(); }
    expect(note()).toBe(t('image-refused-other'));
    expect(sendButton().disabled).toBe(false);
    // Read after all, it is neither added nor takes the note away.
    await stuck.go();
    await settle();
    expect(thumbs()).toBe(0);
    expect(note()).toBe(t('image-refused-other'));
    const gone = gif('gone.gif');
    gone.slice = () => ({ arrayBuffer: () => Promise.reject(new Error('gone')) }) as unknown as Blob;
    paste(gone);
    await until(() => !sendButton().disabled);
    expect(note()).toBe(t('image-refused-other'));
    press();
    await until(() => prompt.mock.calls.length > 0);
    expect(prompt).toHaveBeenCalledTimes(1);
  });

  it('gives another agent nothing of a picture still being read, and says in the chat it was for that it is missing (t-17782)', async () => {
    const { target } = machine();
    show(target, vi.fn());
    type('for the first');
    const same = held('same.gif');
    paste(same.file);
    // Another agent in the very same box, then a box of its own.
    show({ ...target, agentId: 'agent-5' }, vi.fn(), agent({ id: 'n1/agent-5' }));
    expect(note()).toBe('');
    await same.go();
    await settle();
    expect(thumbs()).toBe(0);
    expect(note()).toBe('');
    next();
    source = { connect(on) { on([], true); return { close() {} }; } };
    show(target, vi.fn());
    type('for the first');
    const left = held('left.gif');
    paste(left.file);
    next();
    show({ ...target, agentId: 'agent-5' }, vi.fn(), agent({ id: 'n1/agent-5' }));
    await left.go();
    await settle();
    expect(thumbs()).toBe(0);
    next();
    show(target, vi.fn());
    await settle();
    expect(box().value).toBe('for the first');
    expect(host.textContent).toContain(t('image-draft-lost'));
    expect(sendButton().disabled).toBe(true);
  });

  it('says that a picture is missing which was added behind a message on its way, whether that one went or not (t-17782)', async () => {
    for (const went of [true, false]) {
      const { target } = machine();
      let answer: (r: PromptResult) => void = () => {};
      const prompt = vi.fn(() => new Promise<PromptResult>((r) => { answer = r; }));
      source = { connect(on) { on([], true); return { close() {} }; } };
      next();
      show(target, prompt);
      type('first');
      press();
      await settle();
      expect(prompt).toHaveBeenCalledTimes(1);
      const b = held('b.gif');
      paste(b.file);
      next();
      await act(async () => { answer(went ? { ok: true } : { ok: false, code: 'agent.busy' }); });
      await b.go();
      await settle();
      show(target, prompt);
      await settle();
      expect(host.textContent).toContain(t('image-draft-lost'));
      expect(box().value).toBe(went ? '' : 'first');
    }
  });

  it('keeps the message and its images when it was refused, and sends the same ids again', async () => {
    const { send, target } = machine();
    const prompt = vi.fn<(a: AgentTileModel, text: string, ids?: readonly Uint8Array[]) => Promise<PromptResult>>(async () => ({ ok: false, code: 'agent.queue_full' }));
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look');
    await submit();
    expect(thumbs()).toBe(1);
    expect(box().value).toBe('look');
    prompt.mockResolvedValueOnce({ ok: true });
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
    expect(prompt.mock.calls[1]?.[2]).toEqual(prompt.mock.calls[0]?.[2]);
    expect(thumbs()).toBe(0);
  });

  it('uploads once more when the machine no longer knows the ids (the agent restarted)', async () => {
    const { send, target } = machine();
    const prompt = vi.fn<(a: AgentTileModel, text: string, ids?: readonly Uint8Array[]) => Promise<PromptResult>>(async () => ({ ok: true }));
    prompt.mockResolvedValueOnce({ ok: false, code: 'attach.unknown' });
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look');
    await submit();
    expect(send).toHaveBeenCalledTimes(2);
    expect(prompt).toHaveBeenCalledTimes(2);
    expect(prompt.mock.calls[1]?.[2]).not.toEqual(prompt.mock.calls[0]?.[2]);
    expect(thumbs()).toBe(0);
  });

  it("never sends the message without its images: an upload the owner must allow first, or one refused, says so and sends nothing", async () => {
    let refusal: unknown = { code: 'approval.grant_required' };
    const { target } = machine(() => refusal);
    const prompt = vi.fn(async () => ({ ok: true }));
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look');
    await submit();
    expect(prompt).not.toHaveBeenCalled();
    expect(note()).toBe('Allow it in the question, then send again.');
    expect(thumbs()).toBe(1);
    refusal = { code: 'attach.too_many', params: { limit: '6' } };
    await submit();
    expect(prompt).not.toHaveBeenCalled();
    expect(note()).toBe('Up to 6 images per message.');
    refusal = undefined;
    await submit();
    expect(prompt).toHaveBeenCalledTimes(1);
    expect(thumbs()).toBe(0);
  });

  it("keeps the message when the machine wants the owner's OK for it, and says to send it again (the question never sends it)", async () => {
    const { send, target } = machine();
    const prompt = vi.fn<(a: AgentTileModel, text: string, ids?: readonly Uint8Array[]) => Promise<PromptResult>>(async () => ({ ok: false, code: 'approval.grant_required' }));
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look');
    await submit();
    expect(note()).toBe('Allow it in the question, then send again.');
    expect(thumbs()).toBe(1);
    expect(box().value).toBe('look');
    prompt.mockResolvedValueOnce({ ok: true });
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
    expect(thumbs()).toBe(0);
  });

  it('refuses what is no image, and more than six, in words; the rest are kept', async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(new File([new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])], 'notes.txt', { type: 'text/plain' }), gif('a.gif'));
    expect(thumbs()).toBe(1);
    expect(note()).toBe('Only PNG, JPEG, GIF and WebP images can be sent.');
    await pick(...Array.from({ length: 6 }, (_, i) => gif(`${i}.gif`)));
    expect(thumbs()).toBe(6);
    expect(note()).toBe('Up to 6 images per message.');
  });

  it('removes an image with its button, or the last one with Backspace at the start of the box', async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(gif('a.gif'), gif('b.gif'), gif('c.gif'));
    expect(host.querySelector('[data-composer-image-remove]')?.getAttribute('aria-label')).toBe('Remove image 1');
    act(() => { (host.querySelector('[data-composer-image-remove]') as HTMLButtonElement).click(); });
    expect(thumbs()).toBe(2);
    expect(host.querySelector('[data-composer-image]')?.getAttribute('title')).toBe('b.gif');
    box().setSelectionRange(0, 0);
    act(() => { box().dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true })); });
    expect(thumbs()).toBe(1);
    expect(host.querySelector('[data-composer-image]')?.getAttribute('title')).toBe('b.gif');
  });

  it('takes a pasted image, and still pastes the text that came with it', async () => {
    const { target } = machine();
    show(target, vi.fn());
    const paste = (files: File[], text: string) => {
      const e = new Event('paste', { bubbles: true, cancelable: true }) as Event & { clipboardData: unknown };
      e.clipboardData = { files, getData: (k: string) => (k === 'text/plain' ? text : '') };
      act(() => { box().dispatchEvent(e); });
      return e;
    };
    expect(paste([gif('shot.gif')], '').defaultPrevented).toBe(true);
    await settle();
    expect(thumbs()).toBe(1);
    expect(paste([gif('shot.gif')], 'caption').defaultPrevented).toBe(false);
    await settle();
    expect(thumbs()).toBe(2);
    expect(paste([], 'just text').defaultPrevented).toBe(false);
    await settle();
    expect(thumbs()).toBe(2);
  });

  it("drops what one agent holds when the composer shows another", async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(gif('a.gif'));
    expect(thumbs()).toBe(1);
    show(target, vi.fn(), agent({ id: 'n1/agent-5' }));
    await settle();
    expect(thumbs()).toBe(0);
  });
});

// t-11898: the window crossing the phone width draws the conversation again (the composer unmounts and mounts), and so does opening
// another agent and coming back. A chat agent's unsent words and waiting images stay, per agent, for the window's connection, as a
// terminal agent's words always did; nothing in flight and nothing of another agent's.
describe("a chat composer's draft across a new draw", () => {
  const again = () => { act(() => root.unmount()); root = createRoot(host); };
  // The window crossing the phone width: one commit takes the desktop layout's composer away and draws the phone's (React draws the new
  // one before the old one's cleanup runs).
  const swap = (target: ComposerImages, layout: 'desk' | 'phone') => act(() => root.render(
    <ComposerImagesContext.Provider value={() => target}>
      {layout === 'desk' ? <div key="desk"><PromptBox agent={agent()} source={source} send={vi.fn()} /></div> : <section key="phone"><PromptBox agent={agent()} source={source} send={vi.fn()} /></section>}
    </ComposerImagesContext.Provider>));

  // F518901: the window crosses the phone width while a message is on its way: what was typed after Send is in the new box.
  it('keeps what was typed after Send when the window crosses the phone width before the answer', async () => {
    const { target } = machine();
    let answer: (r: PromptResult) => void = () => {};
    const prompt = vi.fn(() => new Promise<PromptResult>((r) => { answer = r; }));
    const draw = (layout: 'desk' | 'phone') => act(() => root.render(
      <ComposerImagesContext.Provider value={() => target}>
        {layout === 'desk' ? <div key="desk"><PromptBox agent={agent()} source={source} send={prompt} /></div> : <section key="phone"><PromptBox agent={agent()} source={source} send={prompt} /></section>}
      </ComposerImagesContext.Provider>));
    draw('desk');
    type('fix it');
    act(() => { (host.querySelector('form') as HTMLFormElement).requestSubmit(); });
    await settle();
    type('and then this');
    draw('phone');
    await settle();
    expect(box().value).toBe('and then this');
    await act(async () => { answer({ ok: true }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    expect(box().value).toBe('and then this');
  });

  it('keeps the words and the images when the window crosses the phone width, and adds after them', async () => {
    const { target } = machine();
    swap(target, 'desk');
    await pick(gif('a.gif'));
    type('what is in it?');
    swap(target, 'phone');
    await settle();
    expect(box().value).toBe('what is in it?');
    expect(thumbs()).toBe(1);
    await pick(gif('b.gif'));
    // Two thumbnails, with their own keys: removing the second leaves the first.
    expect(thumbs()).toBe(2);
    act(() => { (host.querySelectorAll<HTMLButtonElement>('[data-composer-image-remove]')[1] as HTMLButtonElement).click(); });
    expect(thumbs()).toBe(1);
    expect(host.querySelector('[data-composer-image]')?.getAttribute('title') ?? host.querySelector('[data-composer-image]')?.textContent).toContain('a.gif');
  });

  it("keeps images alone too, gives another agent nothing, and a new connection starts empty", async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(gif('a.gif'));
    again();
    show(target, vi.fn(), agent({ id: 'n1/agent-5' }));
    await settle();
    expect(thumbs()).toBe(0);
    expect(box().value).toBe('');
    again();
    show(target, vi.fn());
    await settle();
    expect(thumbs()).toBe(1);
    again();
    source = { connect(on) { on([], true); return { close() {} }; } };
    show(target, vi.fn());
    await settle();
    expect(thumbs()).toBe(0);
  });

  it('keeps nothing once the message went', async () => {
    const { target } = machine();
    show(target, vi.fn(async () => ({ ok: true })));
    await pick(gif('a.gif'));
    type('look');
    await submit();
    expect(thumbs()).toBe(0);
    again();
    show(target, vi.fn());
    await settle();
    expect(box().value).toBe('');
    expect(thumbs()).toBe(0);
  });

  // t-12566: a send whose answer comes when the person decides. `leaveWith` gives the answer and takes the conversation away in one
  // commit, before the composer is drawn again: the person pressed Send and went to another place in the same moment.
  const answering = () => {
    let answer: (r: PromptResult) => void = () => {};
    return { prompt: vi.fn(() => new Promise<PromptResult>((r) => { answer = r; })), answer: (r: PromptResult) => answer(r) };
  };
  const press = async () => { act(() => { (host.querySelector('form') as HTMLFormElement).requestSubmit(); }); await settle(); };
  const leaveWith = (give: () => void) => act(async () => { give(); for (let i = 0; i < 10; i++) await Promise.resolve(); root.render(<div />); });
  const leave = () => act(() => root.render(<div />));

  it('brings nothing back when the person leaves in the moment the message went', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    type('fix it');
    await press();
    await leaveWith(() => answer({ ok: true }));
    show(target, vi.fn());
    await settle();
    expect(box().value).toBe('');
  });

  it('brings no sent image back either, and keeps what was typed while the message was on its way', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    await pick(gif('a.gif'));
    type('look');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    type('and then this');
    await leaveWith(() => answer({ ok: true }));
    show(target, vi.fn());
    await settle();
    expect(box().value).toBe('and then this');
    expect(thumbs()).toBe(0);
  });

  // F518901: the person left before the answer came. What they typed after Send is theirs; the message on its way is settled by its answer
  // alone: one that went never comes back, one that did not comes back before the later words.
  const typedAfter = async (result: PromptResult, images: boolean) => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    if (images) await pick(gif('a.gif'));
    type('fix it');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    if (images) await pick(gif('b.gif'));
    type('and then this');
    leave();
    await act(async () => { answer(result); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    show(target, vi.fn());
    await settle();
  };
  it('keeps what was typed while the message was on its way when the person left before its answer', async () => {
    await typedAfter({ ok: true }, false);
    expect(box().value).toBe('and then this');
  });
  it('brings a message that did not go back before what was typed after it, with the images of both once', async () => {
    await typedAfter({ ok: false, code: 'agent.exited' }, false);
    expect(box().value).toBe('fix it\n\nand then this');
    leave();
    source = { connect(on) { on([], true); return { close() {} }; } };
    await typedAfter({ ok: false, code: 'agent.exited' }, true);
    expect(box().value).toBe('fix it\n\nand then this');
    expect(thumbs()).toBe(2);
  });
  const COULD_NOT = 'We could not confirm that your message was sent. Before sending it again, look at the input box and the last messages in the agent’s terminal.';
  // Refused as `typed`, the words stand in the agent's own input box and may still go by themselves: a second Send would send them twice.
  const inItsBox: PromptResult = { ok: false, code: 'agent.blocked', params: { reason: 'typed', agent_id: 'a' } };
  it('lets go of a message that stands in the agent\'s input box, with its images, and says where it is', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    await pick(gif('a.gif'));
    type('fix it');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    const line = host.querySelector('[data-send-wait][role=status]') as HTMLElement;
    expect(line.textContent).toBe('');
    await act(async () => { answer(inItsBox); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    expect([box().value, thumbs()]).toEqual(['', 0]);
    // The line that says it was there before it had words, so a screen reader hears them; nothing else says it too.
    expect([...host.querySelectorAll('[role=status], [role=alert]')].filter((e) => e.textContent?.includes('could not confirm'))).toEqual([line]);
    expect(host.querySelector('[data-send-wait]')).toBe(line);
    expect(line.textContent).toBe(COULD_NOT);
    await press();
    expect(prompt).toHaveBeenCalledTimes(1);
  });
  it('brings no message back that stands in the agent\'s input box when the person left before the answer', async () => {
    await typedAfter(inItsBox, false);
    expect(box().value).toBe('and then this');
    // They were away at the answer: the note waited for them, its sentence is what a screen reader is given, and it is said once.
    const note = host.querySelector('[data-returned]');
    expect(note?.querySelector('[role=alert]')?.textContent).toBe(COULD_NOT);
    expect(note?.textContent).toContain('fix it');
    expect(host.querySelector('[data-returned-again]')).toBeNull();
    leave();
    show(machine().target, vi.fn());
    await settle();
    expect(host.querySelector('[data-returned]')).toBeNull();
  });
  it('says nothing of a message left in the agent\'s input box to the person who signs in next', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    type('fix it');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    leave();
    await act(async () => { answer(inItsBox); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    clearReloadDrafts();
    show(target, prompt);
    await settle();
    expect(host.querySelector('[data-returned]')).toBeNull();
  });
  it('tells a person who is back in the chat that the message may stand in the agent\'s input box, and offers no second send', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    type('fix it');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    leave();
    show(target, prompt);
    type('and then this');
    await act(async () => { answer(inItsBox); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    const note = host.querySelector('[data-returned]');
    expect(note?.textContent).toContain('could not confirm');
    expect(note?.textContent).toContain('fix it');
    expect(host.querySelector('[data-returned-again]')).toBeNull();
    expect(box().value).toBe('and then this');
    await press();
    expect(host.querySelector('[data-returned]')).toBeNull();
  });
  it('finds a short failed message in the later words only where they start with it', async () => {
    for (const [sent, later, want] of [['ok', 'look ok then', 'ok\n\nlook ok then'], ['fix it', 'fix it and more', 'fix it and more']] as const) {
      source = { connect(on) { on([], true); return { close() {} }; } };
      const { target } = machine();
      const { prompt, answer } = answering();
      show(target, prompt);
      type(sent);
      await press();
      type(later);
      leave();
      await act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
      show(target, vi.fn());
      await settle();
      expect(box().value).toBe(want);
      leave();
    }
  });
  it('keeps an image added after Send with no other words, and brings back the failed message beside it', async () => {
    for (const [result, words] of [[{ ok: true }, ''], [{ ok: false, code: 'agent.exited' }, 'fix it']] as const) {
      source = { connect(on) { on([], true); return { close() {} }; } };
      const { target } = machine();
      const { prompt, answer } = answering();
      show(target, prompt);
      type('fix it');
      await press();
      await until(() => prompt.mock.calls.length > 0);
      await pick(gif('b.gif'));
      leave();
      await act(async () => { answer(result as PromptResult); for (let i = 0; i < 10; i++) await Promise.resolve(); });
      show(target, vi.fn());
      await settle();
      expect(box().value, JSON.stringify(result)).toBe(words);
      expect(thumbs()).toBe(1);
      leave();
    }
  });
  it('back before the answer: the message on its way is not in the box, whatever the answer', async () => {
    for (const [result, later] of [[{ ok: true }, ''], [{ ok: false, code: 'agent.exited' }, 'fix it']] as const) {
      source = { connect(on) { on([], true); return { close() {} }; } };
      const { target } = machine();
      const { prompt, answer } = answering();
      show(target, prompt);
      type('fix it');
      await press();
      leave();
      show(target, prompt);
      await settle();
      expect(box().value, JSON.stringify(result)).toBe('');
      await act(async () => { answer(result as PromptResult); for (let i = 0; i < 10; i++) await Promise.resolve(); });
      await settle();
      expect(box().value).toBe('');
      expect(host.textContent).not.toContain('No answer came back');
      // One that did not go is the next draft, as before (t-12566's limit: not in the box already shown).
      leave();
      show(target, vi.fn());
      await settle();
      expect(box().value, JSON.stringify(result)).toBe(later);
      leave();
    }
  });

  // t-17828: left while it was on its way, back, and other words typed before or after its answer.
  it('keeps a message that did not go and the words typed on the next visit, whichever came first', async () => {
    for (const answeredFirst of [true, false]) {
      source = { connect(on) { on([], true); return { close() {} }; } };
      const { target } = machine();
      const { prompt, answer } = answering();
      const fails = () => act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
      show(target, prompt);
      type('fix it');
      await press();
      leave();
      show(target, vi.fn());
      await settle();
      if (answeredFirst) await fails();
      type('something else');
      leave();
      if (!answeredFirst) await fails();
      show(target, vi.fn());
      await settle();
      expect(box().value, `answered first: ${answeredFirst}`).toBe('fix it\n\nsomething else');
      type('');
      leave();
    }
  });

  // t-17861: the person is back in the chat when the answer comes.
  const backWhenItFails = async (result: PromptResult, typed = '', first: string[] = [], then: string[] = [], next = vi.fn(async () => ({ ok: true }))) => {
    source = { connect(on) { on([], true); return { close() {} }; } };
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    if (first.length) await pick(...first.map(gif));
    type('fix it');
    await press();
    await until(() => prompt.mock.calls.length > 0);
    leave();
    show(target, next);
    await settle();
    if (then.length) await pick(...then.map(gif));
    if (typed) type(typed);
    await act(async () => { answer(result); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    return { prompt, next };
  };
  const said = () => host.querySelector('[data-returned]');
  const again2 = () => act(() => host.querySelector<HTMLButtonElement>('[data-returned-again]')?.click());

  it('says a message that did not go in the chat open again, leaves what is typed alone, and puts it back before it on a press', async () => {
    await backWhenItFails({ ok: false, code: 'adapter.agent_exited' }, 'something else');
    expect(said()?.textContent).toContain('The agent stopped, so it did not get this.');
    expect(said()?.textContent).toContain('fix it');
    expect(box().value).toBe('something else');
    again2();
    expect(box().value).toBe('fix it\n\nsomething else');
    expect(said()).toBeNull();
    // Taken back once: the next visit has the box as it was, not the message twice.
    leave();
    show(machine().target, vi.fn());
    await settle();
    expect(box().value).toBe('fix it\n\nsomething else');
  });

  it('says it also when the agent ended and the box is empty, with the words to read and nothing to press', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    type('fix it\nand the test');
    await press();
    leave();
    show(target, vi.fn(), agent({ closed: true }));
    await settle();
    await act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    expect(said()?.textContent).toContain('fix it\nand the test');
    expect(host.querySelector('[data-returned-again]')).toBeNull();
    expect(host.querySelector('textarea')).toBeNull();
  });

  // agent-36: the box hides the copy among the chats left, so a reload while the line shows has to store both.
  it.each([['something else', 'fix it\n\nsomething else'], ['', 'fix it']])('keeps it over a reload while the line shows, with "%s" in the box', async (typed, both) => {
    for (const store of [() => { expect(saveReloadDrafts()).toBeUndefined(); }, () => { window.dispatchEvent(new Event('pagehide')); }]) {
      clearReloadDrafts();
      await backWhenItFails({ ok: false, code: 'agent.exited' }, typed, ['a.gif']);
      expect(said()).not.toBeNull();
      store();
      const kept = JSON.parse(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '{}') as Record<string, { text?: string; images?: unknown[] }>;
      expect(kept['prompt:n1/agent-4']?.text).toBe(both);
      expect(kept['prompt:n1/agent-4']?.images).toHaveLength(1);
      window.dispatchEvent(new Event('pageshow'));
      leave();
    }
    clearReloadDrafts();
  });

  it('shows every message that failed, also on an agent that ended', async () => {
    const { target } = machine();
    const one = answering(), two = answering();
    show(target, one.prompt);
    type('first');
    await press();
    leave();
    show(target, two.prompt);
    type('second');
    await press();
    leave();
    show(target, vi.fn(), agent({ closed: true }));
    await settle();
    for (const { answer } of [one, two]) await act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    for (const words of ['first', 'second']) expect(said()?.textContent).toContain(words);
  });

  it('forgets the copy among the chats left once the message is back in the box', async () => {
    clearReloadDrafts();
    await backWhenItFails({ ok: false, code: 'agent.exited' });
    again2();
    type('');
    // Drawn without a way to send (a viewer now): the box is no longer registered, so only a copy left behind would be stored.
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    window.dispatchEvent(new Event('pagehide'));
    expect(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '').not.toContain('fix it');
    window.dispatchEvent(new Event('pageshow'));
    clearReloadDrafts();
  });

  it('sends an unanswered one again under its own key, so the agent gets it once', async () => {
    const { prompt, next } = await backWhenItFails({ ok: false, unanswered: true });
    expect(said()?.textContent).toContain('No answer came back');
    again2();
    expect(box().value).toBe('fix it');
    await press();
    expect((next.mock.calls as unknown[][])[0]?.[3]).toBe((prompt.mock.calls as unknown[][])[0]?.[3]);
  });

  // The leader's condition: the request pinned above the composer moves with the line, so its Allow waits again, both ways.
  it('starts the short wait of a request above the composer again when the line comes and when it goes, and keeps the focus in the box', async () => {
    let guard = undefined as unknown as AnswerGuard;
    function Request() { guard = useAnswerGuard(['r1'], () => 'same request'); return <button type="button">Allow</button>; }
    const { prompt, answer } = answering();
    // The guard is the window's (Console, the phone's page): it stays while the person goes to another page and back.
    const page = (open: boolean, send: typeof prompt) => act(() => root.render(<AnswerHoldsProvider listed={['r1']}><Request />
      <ComposerImagesContext.Provider value={() => undefined}>{open && <PromptBox agent={agent()} source={source} send={send} />}</ComposerImagesContext.Provider></AnswerHoldsProvider>));
    page(true, prompt);
    type('fix it');
    await press();
    page(false, prompt);
    page(true, vi.fn());
    type('something else');
    box().focus();
    const waited = () => act(async () => { await new Promise((r) => setTimeout(r, ATTENTION_DWELL_MS + 50)); });
    const allow = vi.fn();
    await waited();
    expect(guard.canAnswer('r1')).toBe(true);
    await act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    expect(said()).not.toBeNull();
    expect(document.activeElement).toBe(box());
    act(() => guard.answer('r1', allow));
    expect(allow).not.toHaveBeenCalled();
    await waited();
    expect(guard.canAnswer('r1')).toBe(true);
    again2();
    expect(said()).toBeNull();
    expect(document.activeElement).toBe(box());
    act(() => guard.answer('r1', allow));
    expect(allow).not.toHaveBeenCalled();
    await waited();
    act(() => guard.answer('r1', allow));
    expect(allow).toHaveBeenCalledTimes(1);
  });

  it('negative control: a message that went says nothing', async () => {
    await backWhenItFails({ ok: true }, 'something else');
    expect(said()).toBeNull();
    expect(box().value).toBe('something else');
  });

  it('holds no more pictures than one message takes when both had some, and says which stayed out', async () => {
    await backWhenItFails({ ok: false, code: 'agent.exited' }, 'and these', ['a.gif', 'b.gif', 'c.gif', 'd.gif'], ['e.gif', 'f.gif', 'g.gif', 'h.gif']);
    expect(thumbs()).toBe(4);
    again2();
    expect(thumbs()).toBe(6);
    expect(note()).toContain('g.gif, h.gif');
    expect(note()).toContain('Up to 6 images per message.');
  });

  it('does not take a failed message as said already when a later word only begins with it', async () => {
    await backWhenItFails({ ok: false, code: 'agent.exited' }, 'fix item three');
    again2();
    expect(box().value).toBe('fix it\n\nfix item three');
  });

  // t-17828 (agent-305): the copy kept for the visit is gone once the box took it, so its older form never comes back under the new words.
  it('shows only the changed words of a draft that came back, was changed and left again', async () => {
    for (const failed of [false, true]) {
      source = { connect(on) { on([], true); return { close() {} }; } };
      const { target } = machine();
      const { prompt, answer } = answering();
      show(target, prompt);
      type('fix it');
      if (failed) await press();
      leave();
      if (failed) await act(async () => { answer({ ok: false, code: 'agent.exited' }); for (let i = 0; i < 10; i++) await Promise.resolve(); });
      show(target, vi.fn());
      await settle();
      expect(box().value, `failed: ${failed}`).toBe('fix it');
      type('mend that');
      leave();
      show(target, vi.fn());
      await settle();
      expect(box().value, `failed: ${failed}`).toBe('mend that');
      type('');
      leave();
    }
  });

  it('keeps the words and images of a message that did not go, also when the person had left', async () => {
    const { target } = machine();
    for (const left of [false, true]) {
      const { prompt, answer } = answering();
      show(target, prompt);
      if (thumbs() === 0) await pick(gif('a.gif'));
      type('look');
      await press();
      await until(() => prompt.mock.calls.length > 0);
      if (left) { leave(); await act(async () => { answer({ ok: false }); }); await settle(); } else await leaveWith(() => answer({ ok: false }));
      show(target, vi.fn());
      await settle();
      expect(box().value, `left first: ${left}`).toBe('look');
      expect(thumbs(), `left first: ${left}`).toBe(1);
    }
  });

  it("leaves another agent's draft alone, whether the message goes or not", async () => {
    const { target } = machine();
    const other = { ...target, agentId: 'agent-5' };
    for (const ok of [true, false]) {
      show(target, vi.fn());
      await settle();
      type('for the first agent');
      again();
      show(other, vi.fn(async () => ({ ok })), agent({ id: 'n1/agent-5' }));
      type('for the second');
      await submit();
      type('');
      again();
      show(target, vi.fn());
      await settle();
      expect(box().value, `went: ${ok}`).toBe('for the first agent');
      again();
    }
  });

  it('brings nothing back when the message went after the person had left', async () => {
    const { target } = machine();
    const { prompt, answer } = answering();
    show(target, prompt);
    type('fix it');
    await press();
    leave();
    await act(async () => { answer({ ok: true }); });
    show(target, vi.fn());
    await settle();
    expect(box().value).toBe('');
  });
});

describe('restoring chat drafts after a phone drops the page', () => {
  const leave = () => window.dispatchEvent(new Event('pagehide'));
  const reload = () => {
    act(() => root.unmount());
    root = createRoot(host);
    source = { connect(on) { on([], true); return { close() {} }; } };
  };
  afterEach(() => {
    window.dispatchEvent(new Event('pageshow'));
    vi.restoreAllMocks();
    clearReloadDrafts();
  });

  it('reserves a whole set or none of it and checks the bytes again on return', () => {
    const image = { key: 1, bytes: GIF, name: 'one.gif', type: 'image/gif' as const };
    const budget = { left: GIF.length };
    expect(draftImages([image, image], budget)).toEqual({ missingImages: true });
    expect(budget.left).toBe(GIF.length);
    const saved = draftImages([image], budget);
    expect(budget.left).toBe(0);
    expect(readDraftImages(saved.images)).toEqual([image]);
    expect(readDraftImages([{ name: 'bad.gif', data: '!!!!' }])).toBeUndefined();
    expect(readDraftImages([{ name: 'bad.gif', data: btoa('not an image') }])).toBeUndefined();
  });

  it('cannot put back a signed-out draft from a late cleanup', async () => {
    setDraftOwner('local', 'owner');
    const { target } = machine();
    show(target, vi.fn());
    type('private');
    await pick(gif('forgotten.gif'));
    leave();
    clearReloadDrafts();
    reload();
    setDraftOwner('local', 'owner');
    leave();
    show(target, vi.fn());
    expect(box().value).toBe('');
    expect(thumbs()).toBe(0);
  });

  it('recovers the chat already left, without putting its images in the open chat', async () => {
    const { target } = machine();
    show(target, vi.fn());
    type('dün yazdım');
    await pick(gif('önce.gif'));
    reload();
    const other = agent({ id: 'n1/agent-5' });
    show(target, vi.fn(), other);
    type('different');
    leave();
    reload();
    show(target, vi.fn(), other);
    expect(box().value).toBe('different');
    expect(thumbs()).toBe(0);
    reload();
    show(target, vi.fn());
    expect(box().value).toBe('dün yazdım');
    expect(thumbs()).toBe(1);
  });

  it('does not silently send only the words before image support is known', async () => {
    const { target } = machine();
    show(target, vi.fn());
    type('with picture');
    await pick(gif('waiting.gif'));
    leave();
    reload();
    const send = vi.fn(async () => true);
    show(undefined, send);
    expect(thumbs()).toBe(1);
    await submit();
    expect(send).not.toHaveBeenCalled();
    show(target, send);
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
  });

  it.each(['machine', 'kind'] as const)('explains why a restored image blocks sending (%s)', async (reason) => {
    const { target } = machine();
    show(target, vi.fn());
    type('see this');
    await pick(gif('waiting.gif'));
    leave();
    reload();
    const send = vi.fn(async () => true);
    show(undefined, send);
    expect(host.querySelector('[data-image-blocked]')).toBeNull();
    show(reason, send);
    expect(host.querySelector('[data-image-blocked]')?.textContent).toContain(reason === 'machine' ? 'machine' : 'takes no images');
    await submit();
    expect(send).not.toHaveBeenCalled();
    act(() => host.querySelector<HTMLButtonElement>('[data-composer-image-remove]')!.click());
    expect(host.querySelector('[data-image-blocked]')).toBeNull();
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
  });

  it('keeps waiting images without words, then clears them after a successful send', async () => {
    const { target } = machine();
    target.wordless = true;
    show(target, vi.fn());
    await pick(gif('only.gif'));
    leave();
    reload();
    const send = vi.fn(async () => true);
    show(target, send);
    expect(thumbs()).toBe(1);
    expect(send).not.toHaveBeenCalled();
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
    leave();
    reload();
    show(target, vi.fn());
    expect(thumbs()).toBe(0);
  });

  it('keeps the words and warns before sending when the tab has room for no images', async () => {
    const { target } = machine();
    show(target, vi.fn());
    type('keep this');
    await pick(gif('large.gif'));
    const write = Storage.prototype.setItem;
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key, value) {
      if (value.includes('large.gif')) throw new Error('quota');
      write.call(this, key, value);
    });
    leave();
    reload();
    const send = vi.fn(async () => true);
    show(target, send);
    leave();
    reload();
    show(target, send);
    expect(box().value).toBe('keep this');
    expect(thumbs()).toBe(0);
    expect(host.querySelector('[data-draft-images-lost]')).not.toBeNull();
    // agent-305: a loss from an earlier reload is said here already and does not hold the update's Reload.
    expect(saveReloadDrafts()).toBeUndefined();
    await submit();
    expect(send).not.toHaveBeenCalled();
    act(() => host.querySelector<HTMLButtonElement>('[data-draft-images-lost] button')!.click());
    await submit();
    expect(send).toHaveBeenCalledTimes(1);
  });

  it.each([['other', 'owner'], ['local', 'someone']])('never restores for a different hub or person (%s / %s)', async (hub, person) => {
    setDraftOwner('local', 'owner');
    const { target } = machine();
    show(target, vi.fn());
    type('private');
    await pick(gif('private.gif'));
    leave();
    setDraftOwner(hub, person);
    reload();
    leave();
    show(target, vi.fn());
    expect(box().value).toBe('');
    expect(thumbs()).toBe(0);
    expect(JSON.stringify(sessionStorage)).not.toContain('private');
  });

  it('writes nothing on a visible keystroke and forgets a discarded draft', async () => {
    const { target } = machine();
    const writes = vi.spyOn(Storage.prototype, 'setItem');
    show(target, vi.fn());
    type('first');
    type('second');
    await pick(gif('gone.gif'));
    expect(writes).not.toHaveBeenCalled();
    act(() => host.querySelector<HTMLButtonElement>('[data-composer-image-remove]')!.click());
    type('');
    leave();
    reload();
    show(target, vi.fn());
    expect(box().value).toBe('');
    expect(thumbs()).toBe(0);
  });

  // t-13424 joined with t-13750: the real path of a chat left, through the composer (not a stand-in reader).
  const bigGif = (name: string, bytes: number) => new File([GIF, new Uint8Array(bytes - GIF.length)], name, { type: 'image/gif' });
  const MiB = 1024 * 1024;

  it('names a chat left with more images than a reload can ever keep, and keeps none of them in memory for it', async () => {
    const { target } = machine();
    show(target, vi.fn());
    type('look at these');
    await pick(bigGif('huge.gif', 1.6 * MiB));
    show(target, vi.fn(), agent({ id: 'n1/agent-5' }));
    expect(leftImagesNotKept()).toEqual(['prompt:n1/agent-4']);
  });

  it("an image-only chat left with no room: after the reload its loss is said once, no thumbnails, and Send waits", async () => {
    const { target } = machine();
    show(target, vi.fn());
    await pick(bigGif('left.gif', 0.3 * MiB));
    const other = agent({ id: 'n1/agent-5' });
    show(target, vi.fn(), other);
    type('the open chat');
    await pick(bigGif('open.gif', 1.4 * MiB));
    expect(leftImagesNotKept()).toEqual(['prompt:n1/agent-4']);
    leave();
    reload();
    const send = vi.fn(async () => true);
    show(target, send);
    expect(host.querySelectorAll('[data-draft-images-lost]')).toHaveLength(1);
    expect(thumbs()).toBe(0);
    type('now with words');
    await submit();
    expect(send).not.toHaveBeenCalled();
  });
});
