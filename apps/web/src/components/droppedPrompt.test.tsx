// @vitest-environment jsdom
// F519067 (t-13898): a prompt that waited behind a turn and was dropped by the node, not the person, keeps its words in the node's
// notice; the window shows them as the person's message marked "Not sent", says what was not kept, and "Send again" puts the words
// back in the composer without overwriting a draft. A window that does not know the words shows the notice as before.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { noticeText, PROMPT_UNSURE, QUEUE_DROPPED, type ChatLine } from '../net/chat';
import { DroppedPrompt, droppedWords, withWordsBack } from './DroppedPrompt';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const dropped = (text: string, params: Record<string, string> = {}): ChatLine =>
  ({ id: 9, atMs: 1, role: 'agent', kind: 'notice', text, path: '', code: QUEUE_DROPPED, params: { count: '1', entries: '7', ...params } });

it('reads the words of a dropped prompt, and nothing from a notice without them or another notice', () => {
  expect(droppedWords(dropped('do this too', { cut: 'true', images: '2' }))).toEqual({ id: 7, words: 'do this too', cut: true, images: 2, unsure: false });
  expect(droppedWords(dropped(''))).toBeUndefined();
  expect(droppedWords({ ...dropped('x'), code: 'adapter.turn_empty' })).toBeUndefined();
  expect(droppedWords({ ...dropped('x'), kind: 'text' })).toBeUndefined();
  expect(droppedWords(dropped('x', { images: 'many' }))?.images).toBe(0);
});

it('puts the words back without overwriting a draft', () => {
  expect(withWordsBack('', 'do this too')).toBe('do this too');
  expect(withWordsBack('  \n', 'do this too')).toBe('do this too');
  expect(withWordsBack('my draft\n', 'do this too')).toBe('my draft\n\ndo this too');
});

it('a window that does not know the words shows the notice as before', () => {
  const tr = (id: string, args?: Record<string, string>) => t(id, args);
  expect(noticeText(dropped('do this too'), tr)).toBe(noticeText(dropped(''), tr));
  expect(noticeText(dropped('do this too'), tr)).not.toContain('do this too');
  // One prompt is said in the singular; several as before.
  expect(noticeText(dropped(''), tr)).toBe(t('notice-adapter-queue_dropped-one'));
  expect(noticeText(dropped('', { count: '2', entries: '7,8' }), tr)).toBe(t('notice-adapter-queue_dropped', { count: '2' }));
});

const draw = async (line: ChatLine, held: boolean, onSendAgain?: (w: string) => void) => {
  await act(async () => { root.render(<DroppedPrompt line={line} held={held} onSendAgain={onSendAgain}><span data-sentence>{'sentence'}</span></DroppedPrompt>); });
  return host;
};

it('shows the words as a message not sent, with Send again for someone who can send', async () => {
  const again = vi.fn();
  const h = await draw(dropped('do this too'), false, again);
  expect(h.querySelector('[data-sentence]')).not.toBeNull();
  expect(h.querySelector('[data-user-message]')?.textContent).toContain('do this too');
  expect(h.textContent).toContain(t('chat-not-sent-mark'));
  act(() => (h.querySelector('[data-send-again]') as HTMLButtonElement).click());
  expect(again).toHaveBeenCalledWith('do this too');
  expect(h.querySelector('[data-dropped-cut]')).toBeNull();
  expect(h.querySelector('[data-dropped-images]')).toBeNull();
});

it('does not draw the words twice when the window still holds the message, and gives a viewer no button', async () => {
  const h = await draw(dropped('do this too'), true, vi.fn());
  expect(h.querySelector('[data-user-message]')).toBeNull();
  expect(h.querySelector('[data-send-again]')).not.toBeNull();
  const v = await draw(dropped('do this too'), false);
  expect(v.querySelector('[data-send-again]')).toBeNull();
  expect(v.querySelector('[data-user-message]')).not.toBeNull();
});

it('says when the end of the words or the images were not kept', async () => {
  const h = await draw(dropped('long…', { cut: 'true', images: '2' }), false, vi.fn());
  expect(h.querySelector('[data-dropped-cut]')?.textContent).toBe(t('chat-not-sent-cut'));
  expect(h.querySelector('[data-dropped-images]')?.textContent).toBe(t('chat-not-sent-images', { count: 2 }));
});

it('says that a prompt of images alone lost its image, with nothing to send again', async () => {
  expect(droppedWords(dropped('', { images: '1' }))).toEqual({ id: 7, words: '', cut: false, images: 1, unsure: false });
  const h = await draw(dropped('', { images: '1' }), false, vi.fn());
  expect(h.querySelector('[data-dropped-images]')?.textContent).toBe(t('chat-not-sent-images', { count: 1 }));
  expect(h.querySelector('[data-user-message]')).toBeNull();
  expect(h.querySelector('[data-send-again]')).toBeNull();
});

it('draws only the notice for a drop without words', async () => {
  const h = await draw(dropped(''), false, vi.fn());
  expect(h.querySelector('[data-dropped-prompt]')).toBeNull();
  expect(h.querySelector('[data-send-again]')).toBeNull();
  expect(h.querySelector('[data-sentence]')).not.toBeNull();
});

it('a prompt nobody knows the end of is never called not sent, and its words go back only when asked', async () => {
  const unsure = { ...dropped('do this too'), code: PROMPT_UNSURE };
  const tr = (id: string, args?: Record<string, string>) => t(id, args);
  expect(noticeText(unsure, tr)).toBe(t('notice-adapter-prompt_unsure'));
  const again = vi.fn();
  const h = await draw(unsure, false, again);
  expect(h.querySelector('[data-user-message]')?.textContent).toContain('do this too');
  expect(h.textContent).not.toContain(t('chat-not-sent-mark'));
  expect(again).not.toHaveBeenCalled();
  act(() => (h.querySelector('[data-send-again]') as HTMLButtonElement).click());
  expect(again).toHaveBeenCalledWith('do this too');
});
