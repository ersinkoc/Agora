// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { ChatLine } from '../net/chat';
import { ChatDownload } from './ChatDownload';
import { ConversationHistory } from './ConversationHistory';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent: ChatLine = { id: 1, atMs: 1, text: 'result', path: '', kind: 'tool', role: 'agent', output: '[redacted]' };
const page = { lines: [agent], more: false };
const denied = Object.assign(new Error('auth.forbidden'), { code: 'auth.forbidden' });
const host = document.createElement('div');
const mount = () => {
  setLanguage('en');
  document.body.append(host);
  const root = createRoot(host);
  const create = vi.fn(() => 'blob:conversation');
  vi.stubGlobal('URL', class extends URL { static createObjectURL = create; static revokeObjectURL = vi.fn(); });
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
  return { root, create, click };
};
afterEach(() => {
  host.remove();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});
const button = () => [...document.querySelectorAll('button')].find(el => el.textContent === t('chat-md-download'));

it.each([true, false])('a member gets the history action only with read access to that agent (%s)', async allowed => {
  const { root, create } = mount();
  const older = vi.fn(async () => { if (!allowed) throw denied; return page; });
  try {
    await act(async () => root.render(<ConversationHistory name="one" items={[]} older={older} />));
    expect(older).not.toHaveBeenCalled();
    await act(async () => host.querySelector('button')!.click());
    expect(older).toHaveBeenCalledTimes(1);
    expect(!!button()).toBe(allowed);
    expect(create).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); }
});

it('downloads a local Markdown file after a fresh read and keeps the redaction marker', async () => {
  const { root, create, click } = mount();
  const read = vi.fn(async () => page);
  try {
    await act(async () => root.render(<ChatDownload read={read} />));
    await act(async () => button()!.click());
    expect(read).toHaveBeenCalledTimes(2);
    expect(click).toHaveBeenCalledOnce();
    expect((click.mock.contexts[0] as HTMLAnchorElement).download).toBe('conversation.md');
    const blob = vi.mocked(URL.createObjectURL).mock.calls[0]![0] as Blob;
    expect(create).toHaveBeenCalledOnce();
    expect(blob.type).toContain('text/markdown');
    const reader = new FileReader();
    const text = new Promise(resolve => { reader.onload = () => resolve(reader.result); });
    reader.readAsText(blob);
    expect(await text).toContain('[redacted]');
  } finally { act(() => root.unmount()); }
});

it('does not download cached messages when a grant is withdrawn', async () => {
  const { root, create } = mount();
  const read = vi.fn(async () => page).mockResolvedValueOnce(page).mockRejectedValueOnce(denied);
  try {
    await act(async () => root.render(<ChatDownload read={read} />));
    await act(async () => button()!.click());
    expect(create).not.toHaveBeenCalled();
    expect(button()).toBeUndefined();
    expect(host.querySelector('[role=alert]')).toBeTruthy();
  } finally { act(() => root.unmount()); }
});

it('closing the view cancels a download still reading a page', async () => {
  const { root, create } = mount();
  let resolve!: (value: typeof page) => void;
  const read = vi.fn(() => new Promise<typeof page>(done => { resolve = done; })).mockResolvedValueOnce(page);
  await act(async () => root.render(<ChatDownload read={read} />));
  await act(async () => button()!.click());
  act(() => root.unmount());
  await act(async () => resolve(page));
  expect(create).not.toHaveBeenCalled();
});

it('never offers an export for an empty or unsupported history', async () => {
  const { root, create } = mount();
  try {
    await act(async () => root.render(<ChatDownload read={async () => ({ lines: [], more: false })} />));
    expect(button()).toBeUndefined();
    expect(create).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); }
});

it('a late read for the previous agent cannot grant the next agent a download', async () => {
  const { root, create } = mount();
  let resolve!: (value: typeof page) => void;
  const previous = () => new Promise<typeof page>(done => { resolve = done; });
  try {
    await act(async () => root.render(<ChatDownload read={previous} />));
    await act(async () => root.render(<ChatDownload read={async () => { throw denied; }} />));
    await act(async () => resolve(page));
    expect(button()).toBeUndefined();
    expect(create).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); }
});

it('pins the displayed archive on click and never downloads a replacement', async () => {
  const { root, create } = mount();
  const version = new Uint8Array(32).fill(1);
  const read = vi.fn(async () => ({ ...page, archiveVersion: new Uint8Array(32).fill(2) }));
  try {
    await act(async () => root.render(<ChatDownload read={read} version={version} />));
    expect(read).not.toHaveBeenCalled();
    await act(async () => button()!.click());
    expect(read).toHaveBeenCalledExactlyOnceWith(0, new Uint8Array());
    expect(create).not.toHaveBeenCalled();
    expect(host.querySelector('[role=alert]')?.textContent).toBe(t('chat-md-failed'));
  } finally { act(() => root.unmount()); }
});

it('blocks duplicate saves and permits a fresh retry after a transient failure', async () => {
  const { root, create, click } = mount();
  let reject!: (error: Error) => void;
  const read = vi.fn(async () => page).mockResolvedValueOnce(page)
    .mockImplementationOnce(() => new Promise<typeof page>((_, fail) => { reject = fail; }));
  try {
    await act(async () => root.render(<ChatDownload read={read} />));
    await act(async () => button()!.click());
    const saving = host.querySelector('button')!;
    expect(saving.disabled).toBe(true);
    expect(saving.textContent).toBe(t('chat-md-saving'));
    await act(async () => saving.click());
    expect(read).toHaveBeenCalledTimes(2);
    await act(async () => reject(Object.assign(new Error('offline'), { code: 'offline' })));
    expect(create).not.toHaveBeenCalled();
    expect(host.querySelector('[role=alert]')).toBeTruthy();
    const retry = button();
    expect(retry).toBeDefined();
    expect(retry!.disabled).toBe(false);
    await act(async () => retry!.click());
    expect(read).toHaveBeenCalledTimes(3);
    expect(click).toHaveBeenCalledOnce();
    expect(host.querySelector('[role=alert]')).toBeNull();
    expect(button()?.disabled).toBe(false);
  } finally { act(() => root.unmount()); }
});

it('releases the downloaded URL after the click even when the dialog is closed', async () => {
  const { root, click } = mount();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    await act(async () => root.render(<ChatDownload read={async () => page} />));
    await act(async () => button()!.click());
    expect(click).toHaveBeenCalledOnce();
    expect((click.mock.contexts[0] as HTMLAnchorElement).href).toBe('blob:conversation');
    expect(URL.revokeObjectURL).not.toHaveBeenCalled();
  } finally {
    act(() => root.unmount());
    vi.runOnlyPendingTimers();
    vi.useRealTimers();
  }
  expect(URL.revokeObjectURL).toHaveBeenCalledExactlyOnceWith('blob:conversation');
});
