import { expect, it, vi } from 'vitest';
import { t } from '../i18n';
import type { ChatLine } from './chat';
import { chatMarkdown, type HistoryReader } from './chatMarkdown';

const line = (id: number, text = String(id)): ChatLine => ({ id, atMs: 1, text, role: 'agent', kind: 'text', path: '' });
const render = (read: HistoryReader, version?: Uint8Array) => chatMarkdown(read, new AbortController().signal, version);

it('walks backwards from the newest page but writes oldest first, even at tied times', async () => {
  const read = vi.fn(async (id: number) => id ? { lines: [line(1), line(2)], more: false } : { lines: [line(3), line(4)], more: true });
  const md = await render(read);
  expect(read.mock.calls.map(([id]) => id)).toEqual([0, 3]);
  expect(md.match(/^\d+$/gm)).toEqual(['1', '2', '3', '4']);
  expect(md).not.toContain(t('chat-md-cut'));
});

it('keeps already redacted tool output literal without exporting unrelated fields', async () => {
  const original = 'synthetic-private-value';
  const output = 'result [redacted]\n~~~\n# heading\n[link](example)\n~~~~';
  const tool: ChatLine = { ...line(1, 'build'), kind: 'tool', output, callId: original, params: { detail: original } };
  const md = await render(async () => ({ lines: [tool], more: false }));
  expect(md).toBe('## ' + t('tool-name') + '\n\n~~~~~\nbuild\n' + output + '\n~~~~~\n');
  expect(md).not.toContain(original);
});

it.each([false, true])('counts UTF-8 bytes and marks only missing history (more=%s)', async more => {
  const text = 'ü'.repeat(2 * 1024 * 1024);
  const read = vi.fn(async () => ({ lines: [line(1, text)], more }));
  const md = await render(read);
  expect(md.startsWith(t('chat-md-cut'))).toBe(more);
  expect(md).toContain(text);
  expect(read).toHaveBeenCalledTimes(1);
});

it('keeps the newest complete entries when an older one would cross the byte limit', async () => {
  const md = await render(async () => ({ lines: [line(1, 'omit'), { ...line(2, 'x'), output: 'ü'.repeat(2097150) }], more: false }));
  expect(md.startsWith(t('chat-md-cut'))).toBe(true);
  expect(md).not.toContain('omit');
});

it.each([4000, 4001])('stops at 4000 entries without an extra page for %i rows', async count => {
  const read = vi.fn(async (before: number) => {
    const end = (before || count + 1) - 1;
    return { lines: Array.from({ length: 100 }, (_, i) => line(end - 99 + i)), more: end > 100 };
  });
  const md = await render(read);
  expect(read).toHaveBeenCalledTimes(40);
  expect(md.startsWith(t('chat-md-cut'))).toBe(count > 4000);
  const ids = md.match(/^\d+$/gm)!;
  expect([ids.length, ids[0], ids.at(-1)]).toEqual([4000, String(count - 3999), String(count)]);
});

it('pins the displayed archive version across pages and rejects a replaced archive', async () => {
  const version = new Uint8Array(32).fill(3);
  const read = vi.fn(async (before: number, opaque: Uint8Array) => {
    expect(opaque).toEqual(before ? version : new Uint8Array());
    return { lines: [line(before ? 1 : 2)], more: !before, archiveVersion: before ? new Uint8Array(32) : version };
  });
  await expect(render(read, version)).rejects.toThrow('chat.history_changed');
  expect(read).toHaveBeenCalledTimes(2);
});

it('does not save partial history when a later page fails or repeats', async () => {
  await expect(render(async (before: number) => {
    if (before) throw new Error('auth.forbidden');
    return { lines: [line(2)], more: true };
  })).rejects.toThrow('auth.forbidden');
  await expect(render(async () => ({ lines: [line(2)], more: true }))).rejects.toThrow('chat.history_changed');
});

it('includes the last whole line below the limit and never splits multibyte text', async () => {
  const oldest = line(1, 'ü');
  const recent = line(2, 'x'.repeat(4 * 1024 * 1024 - 1));
  const md = await render(async () => ({ lines: [oldest, recent], more: false }));
  expect(md.startsWith(t('chat-md-cut'))).toBe(true);
  expect(md).not.toContain('ü');
  expect(md).toContain(recent.text);
});

it('preserves the displayed archive version when loading earlier pages', async () => {
  const version = new Uint8Array(32).fill(9);
  const md = await render(async (before, token) => {
    expect(token).toEqual(before ? version : new Uint8Array());
    return { lines: [line(before ? 1 : 2)], more: !before, archiveVersion: version };
  }, version);
  expect(md.match(/^\d+$/gm)).toEqual(['1', '2']);
});

it('includes user text, plans, file changes and a shortened output notice', async () => {
  const lines: ChatLine[] = [
    { ...line(1, 'please check'), role: 'user' },
    { ...line(2), kind: 'plan', steps: [{ text: 'tested', status: 'completed' }, { text: 'review' }] },
    { ...line(3, '+new'), kind: 'diff', path: 'example.txt' },
    { ...line(4, 'test'), kind: 'tool', output: 'short', outputCut: true },
  ];
  const md = await render(async () => ({ lines, more: false }));
  expect(md.startsWith('## ' + t('chat-you'))).toBe(true);
  expect(md).toContain('[x] tested\n[ ] review');
  expect(md).toContain('example.txt\n+new');
  expect(md).toContain('short\n' + t('tool-output-cut'));
});

it('rejects a changed archive even on the first read, before any text is saved', async () => {
  const read = async () => ({ lines: [line(1)], more: false, archiveVersion: new Uint8Array(32).fill(1) });
  await expect(render(read, new Uint8Array(32))).rejects.toThrow('chat.history_changed');
});

it('does not silently replace missing history with a partial file', async () => {
  await expect(render(async before => before ? { lines: [], more: false } : { lines: [line(2)], more: true }))
    .rejects.toThrow('chat.history_unavailable');
});
