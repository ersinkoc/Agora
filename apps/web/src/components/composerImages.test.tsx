// @vitest-environment jsdom
// ADR-0199 step 2b (t-11708, docs/ux/image-paste.md section 5): images in a chat agent's composer go with the next message.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { idHex, sentImage } from '../net/sentImages';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { ComposerImagesContext, type ComposerImages } from '../terminal/paneImages';
import { PromptBox } from './PromptBox';
import type { PromptResult } from './chatActions';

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

function show(target: ComposerImages | undefined, prompt: (a: AgentTileModel, text: string, ids?: readonly Uint8Array[]) => Promise<boolean | PromptResult>, a = agent()) {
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

describe("a chat composer's images", () => {
  it('offers an image button only where the window has a target for the agent', () => {
    const { target } = machine();
    show(target, vi.fn());
    const add = host.querySelector('[data-composer-image-add]');
    expect(add?.getAttribute('aria-label')).toBe('Add images (up to 6)');
    const input = host.querySelector<HTMLInputElement>('[data-composer-image-pick]');
    expect(input?.accept).toBe('image/png,image/jpeg,image/gif,image/webp');
    expect(input?.multiple).toBe(true);
    show(undefined, vi.fn());
    expect(host.querySelector('[data-composer-image-add]')).toBeNull();
    // A viewer's window (no send) and a closed agent: none, whatever the lookup says.
    act(() => root.render(<ComposerImagesContext.Provider value={() => target}><PromptBox agent={agent()} source={source} /></ComposerImagesContext.Provider>));
    expect(host.querySelector('[data-composer-image-add]')).toBeNull();
    show(target, vi.fn(), agent({ closed: true } as Partial<AgentTileModel>));
    expect(host.querySelector('[data-composer-image-add]')).toBeNull();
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

