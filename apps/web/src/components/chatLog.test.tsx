// @vitest-environment jsdom
// t-11614 slice 3 (docs/ux/agent-chat.md): the log. F8 your message's foot, F9 a running group's words, F11 the working line (F13, touch
// Copy in a reply's meta row, is in chatTouch.test.tsx).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import type { ChatLine } from '../net/chat';
import { runningCall, ToolSteps, UserText, WorkingLine } from './ChatEntry';
import { forgetSent, idHex, rememberSent } from '../net/sentImages';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const line = (id: number, text: string, over: Partial<ChatLine> = {}): ChatLine => ({ id, atMs: 0, role: 'user', kind: 'text', text, path: '', ...over });
const dom = (html: string) => { const host = document.createElement('div'); host.innerHTML = html; return host; };

describe('your message (F8)', () => {
  beforeEach(() => setLanguage('en'));

  it('keeps only the text in the bubble; its time and Copy are one row under it, inside the hover group', () => {
    const host = dom(renderToStaticMarkup(<UserText line={line(1, 'go', { atMs: Date.UTC(2026, 11, 20, 9, 5) })} />));
    const bubble = host.querySelector('[data-role="user"]') as HTMLElement;
    expect(bubble.textContent).toBe('You: go');
    expect(bubble.querySelector('button')).toBeNull();
    const foot = host.querySelector('[data-user-foot]') as HTMLElement;
    expect(foot.parentElement).toBe(bubble.parentElement);
    expect(foot.previousElementSibling).toBe(bubble);
    expect(foot.querySelector('button[aria-label="Copy message"]')).not.toBeNull();
    expect(foot.textContent).toMatch(/\d{1,2}:\d{2}/);
    // Copy shows on hover of either: the group is the wrapper of both.
    expect(bubble.parentElement?.className).toContain('group/msg');
    expect(bubble.className).not.toContain('group/msg');
  });

  it('says Waiting and Not sent beside the time in that row, and still draws the bubble quieter', () => {
    const waiting = dom(renderToStaticMarkup(<UserText line={line(2, 'next')} state="waiting" />));
    expect(waiting.querySelector('[data-role="user"]')?.getAttribute('data-queued')).toBe('waiting');
    expect(waiting.querySelector('[data-role="user"]')?.className).toContain('border-dashed');
    expect(waiting.querySelector('[data-user-foot] .ide-chip')?.textContent).toBe('Waiting');
    // Copy leads the time; the state is outside that part, so it is in sight without a pointer on the message.
    expect(waiting.querySelector('[data-user-foot] .ide-chip')?.closest('[class*=opacity-0]')).toBeNull();
    expect(waiting.querySelector('[data-user-foot] > div')?.firstElementChild?.getAttribute('aria-label')).toBe('Copy message');
    const dropped = dom(renderToStaticMarkup(<UserText line={line(3, 'next')} state="not-sent" />));
    expect(dropped.querySelector('[data-user-foot] .ide-chip')?.textContent).toBe('Not sent');
  });

  // ADR-0199 Amendment A (docs/ux/image-paste.md section 5a).
  it('shows the images it carried above its words: this window\'s thumbnail, or a tile with the size and the type in its name', () => {
    const mine = Uint8Array.from({ length: 16 }, (_, i) => i);
    rememberSent(mine, { name: 'plan.png', thumb: 'data:image/jpeg;base64,AA' });
    const images = [{ id: idHex(mine), mime: 'image/png' as const, size: 245_760 }, { id: 'ff'.repeat(16), mime: 'image/jpeg' as const, size: 1_572_864 }];
    const host = dom(renderToStaticMarkup(<UserText line={line(4, 'look', { images })} />));
    const list = host.querySelector('[data-role="user"] [data-chat-images]') as HTMLElement;
    expect(list.getAttribute('aria-label')).toBe('2 images sent with this message');
    expect(list.nextElementSibling?.textContent).toBe('You: look');
    const [thumb, tile] = [...list.querySelectorAll('[data-chat-image]')];
    expect(thumb?.getAttribute('data-chat-image')).toBe('thumb');
    expect(thumb?.getAttribute('title')).toBe('plan.png');
    expect(thumb?.querySelector('img')?.getAttribute('alt')).toBe('PNG image, 240 KB');
    expect(tile?.getAttribute('data-chat-image')).toBe('tile');
    expect(tile?.querySelector('[role=img]')?.getAttribute('aria-label')).toBe('JPEG image, 1.5 MB');
    expect(tile?.textContent).toBe('1.5 MB');
    // Copy copies the words only, and a message with no images draws no list.
    expect(dom(renderToStaticMarkup(<UserText line={line(5, 'go')} />)).querySelector('[data-chat-images]')).toBeNull();
    forgetSent();
  });

  // ADR-0199 Amendment B: a message of images with no words draws its images alone, waiting or not.
  it('draws a message of images with no words as its images alone: no empty line of words, no Copy', () => {
    const images = [{ id: 'ab'.repeat(16), mime: 'image/png' as const, size: 245_760 }];
    for (const state of [undefined, 'waiting'] as const) {
      const host = dom(renderToStaticMarkup(<UserText line={line(6, '', { images })} state={state} />));
      const bubble = host.querySelector('[data-role="user"]') as HTMLElement;
      expect(bubble.querySelector('[data-chat-images]')).not.toBeNull();
      expect(bubble.querySelector('.whitespace-pre-wrap')).toBeNull();
      expect(bubble.textContent).toBe('You: 240 KB');
      expect(host.querySelector('[data-user-foot] button')).toBeNull();
      expect(!!host.querySelector('[data-user-foot] .ide-chip')).toBe(state === 'waiting');
    }
    // Words with images keep both, and Copy.
    const worded = dom(renderToStaticMarkup(<UserText line={line(7, 'look', { images })} />));
    expect(worded.querySelector('[data-user-foot] button')).not.toBeNull();
  });
});

const tool = (id: number, callKind: ChatLine['callKind'], status?: ChatLine['status']): ChatLine =>
  ({ id, atMs: 0, role: 'agent', kind: 'tool', text: JSON.stringify({ tool: 'x', arguments: callKind === 'run' ? { command: 'npm test' } : { file_path: `src/f${id}.rs` } }), path: '', callId: `c${id}`, callKind, ...(status ? { status } : {}) });

describe('a group that still runs (F9)', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); });
  const kinds = (lines: ChatLine[], over: Partial<Parameters<typeof ToolSteps>[0]> = {}) => {
    act(() => root.render(<ToolSteps lines={lines} {...over} />));
    return host.querySelector('[data-kinds]')?.firstChild?.textContent;
  };

  it('says the calls that run in the present tense and the finished ones in the past', () => {
    expect(kinds([tool(1, 'run', 'in_progress')])).toBe('Running a command');
    expect(kinds([tool(1, 'read', 'completed'), tool(2, 'read', 'completed'), tool(3, 'run', 'in_progress')])).toBe('Read 2 files, running a command');
    expect(kinds([tool(1, 'run', 'completed'), tool(2, 'run', 'completed'), tool(3, 'run', 'in_progress')])).toBe('Ran 2 commands, running a command');
    expect(kinds([tool(1, 'run', 'completed')])).toBe('Ran a command');
  });

  it('never says Running for a group whose turn is over, and with no per-call status only the last call runs', () => {
    expect(kinds([tool(1, 'read', 'completed'), tool(2, 'run', 'in_progress')], { ended: true })).toBe('Read a file, ran a command');
    expect(kinds([tool(1, 'read'), tool(2, 'run')], { running: true })).toBe('Read a file, running a command');
    expect(kinds([tool(1, 'read'), tool(2, 'run')])).toBe('Read a file, ran a command');
  });

  it('uses the Turkish words for what an agent is doing now', () => {
    setLanguage('tr');
    expect(kinds([tool(1, 'run', 'completed'), tool(2, 'run', 'in_progress')])).toBe('1 komut çalıştırdı, komut çalışıyor');
  });
});

describe('the working line (F11)', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

  it('names the call that runs now and counts its seconds on this window\'s clock, outside what the status says', () => {
    vi.useFakeTimers();
    vi.setSystemTime(Date.UTC(2026, 11, 20, 10, 0, 0));
    const lines = [line(1, 'test it'), tool(2, 'read', 'completed'), tool(3, 'run', 'in_progress')];
    act(() => root.render(<WorkingLine lines={lines} />));
    const status = host.querySelector('[role="status"]') as HTMLElement;
    expect(status.textContent).toBe('Running a command');
    expect(host.querySelector('[data-working-time]')).toBeNull();
    act(() => { vi.advanceTimersByTime(12_000); });
    const time = host.querySelector('[data-working-time]');
    expect(time?.textContent).toBe(' · 12 s');
    expect(time?.getAttribute('aria-hidden')).toBe('true');
    expect(status.textContent).toBe('Running a command');
    // The next call starts its own count.
    act(() => root.render(<WorkingLine lines={[...lines.slice(0, 2), tool(3, 'run', 'completed'), tool(4, 'edit', 'in_progress')]} />));
    expect(host.querySelector('[role="status"]')?.textContent).toBe('Editing files');
    expect(host.querySelector('[data-working-time]')).toBeNull();
  });

  it('says Working… with no running call, an older node, or only a call left from a turn that ended', () => {
    act(() => root.render(<WorkingLine lines={[line(1, 'go')]} />));
    expect(host.querySelector('[role="status"]')?.textContent).toBe('Working…');
    expect(runningCall([line(1, 'go'), tool(2, 'run')])).toBeUndefined();
    expect(runningCall([tool(1, 'run', 'in_progress'), line(2, 'next')])).toBeUndefined();
    // A prompt that waits behind this turn does not end it.
    expect(runningCall([tool(1, 'run', 'in_progress'), line(2, 'next', { queued: true })])?.id).toBe(1);
  });
});

// The 0.3.89 polish pass: a conversation's entries are memo components, so a language chosen in Settings never reached the ones already
// drawn (a Turkish window kept "Copy message", "1 of 2 done", "03:21 PM"). Each one that shows words follows the language itself.
describe('a drawn entry follows a language chosen later', () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });

  it('redraws a person\'s message and its copy button in the new language, with nothing else drawn again', () => {
    act(() => root.render(<UserText line={line(1, 'go')} />));
    expect(host.querySelector('button')?.getAttribute('aria-label')).toBe('Copy message');
    expect(host.textContent).toContain('You:');
    act(() => setLanguage('tr'));
    expect(host.querySelector('button')?.getAttribute('aria-label')).toBe('Mesajı kopyala');
    expect(host.textContent).toContain('Siz:');
  });
});
