// @vitest-environment jsdom
// An earlier conversation keeps the node's words of a prompt it dropped, without offering to resend into another run.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import { PROMPT_UNSURE, QUEUE_DROPPED, type ChatLine } from '../net/chat';
import { EarlierChat } from './EarlierChat';
import { CommandError } from '../net/live';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
let trigger: HTMLButtonElement;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div'); trigger = document.createElement('button');
  document.body.append(host, trigger); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); trigger.remove(); });

const notice = (text: string, params: Record<string, string> = {}, code = QUEUE_DROPPED): ChatLine => ({
  id: 9, atMs: 1, role: 'agent', kind: 'notice', text, path: '', code, params: { count: '1', entries: '7', ...params },
});
async function show(lines: ChatLine[]) {
  await act(async () => root.render(<EarlierChat trigger={trigger} close={() => {}}
    load={async () => ({ lines, archiveVersion: new Uint8Array([1]), more: false })} />));
  return document.querySelector('[role=dialog]') as HTMLElement;
}

for (const language of ['en', 'tr'] as const) {
  it(`shows a dropped prompt's saved words, loss notes and no Send again in ${language}`, async () => {
    setLanguage(language);
    await languageReady();
    expect(document.documentElement.lang).toBe(language);
    const dialog = await show([notice('keep [REDACTED]\n<script>never run</script>', { cut: 'true', images: '2' })]);
    const message = dialog.querySelector('[data-user-message]');
    expect(message?.textContent).toContain('keep [REDACTED]\n<script>never run</script>');
    expect(message?.textContent).toContain(t('chat-not-sent-mark'));
    expect(dialog.querySelector('script')).toBeNull();
    expect(dialog.querySelector('[data-dropped-cut]')?.textContent).toBe(t('chat-not-sent-cut'));
    expect(dialog.querySelector('[data-dropped-images]')?.textContent).toBe(t('chat-not-sent-images', { count: 2 }));
    expect(dialog.querySelector('[data-send-again]')).toBeNull();
  });
}

it('does not repeat a dropped prompt whose original entry is in this page, and marks that entry not sent', async () => {
  const dropped = notice('keep these words');
  const original: ChatLine = { id: 7, atMs: 0, role: 'user', kind: 'text', text: dropped.text, path: '', queued: true };
  const dialog = await show([original, dropped]);
  expect(dialog.querySelectorAll('[data-user-message]')).toHaveLength(1);
  expect(dialog.querySelector('[data-user-message]')?.textContent).toContain(t('chat-not-sent-mark'));
  expect(dialog.querySelector('[data-send-again]')).toBeNull();
});

it('an unsure send keeps its words and uncertainty, never a Not sent mark, when the original entry is outside the page', async () => {
  const dialog = await show([notice('was this received?', {}, PROMPT_UNSURE)]);
  expect(dialog.querySelector('[data-user-message]')?.textContent).toContain('was this received?');
  expect(dialog.textContent).toContain(t('notice-adapter-prompt_unsure'));
  expect(dialog.querySelector('[data-queued=not-sent]')).toBeNull();
  expect(dialog.querySelector('[data-send-again]')).toBeNull();
});

it('an unsure send with its original entry is displayed once', async () => {
  const unsure = notice('already kept', {}, PROMPT_UNSURE);
  const original: ChatLine = { id: 7, atMs: 0, role: 'user', kind: 'text', text: unsure.text, path: '' };
  const dialog = await show([original, unsure]);
  expect(dialog.querySelectorAll('[data-user-message]')).toHaveLength(1);
  expect(dialog.querySelector('[data-queued=not-sent]')).toBeNull();
});

it('a drop without saved words still shows its sentence, and an image-only drop says what was lost', async () => {
  const dialog = await show([notice(''), { ...notice('', { images: '1' }), id: 10 }]);
  expect(dialog.textContent).toContain(t('notice-adapter-queue_dropped-one'));
  expect(dialog.querySelectorAll('[data-dropped-prompt]')).toHaveLength(1);
  expect(dialog.querySelector('[data-dropped-images]')?.textContent).toBe(t('chat-not-sent-images', { count: 1 }));
  expect(dialog.querySelector('[data-user-message]')).toBeNull();
  expect(dialog.querySelector('[data-send-again]')).toBeNull();
});

// t-19522: only "no session was saved" says so; a refusal, an older machine or an agent the machine no longer has says what it is.
it.each([
  ['auth.forbidden', { action: 'TaskAnchorConversationRead' }, 'refused-role', {}],
  ['auth.forbidden', {}, 'refused-forbidden', { named: 'no', machine: '' }],
  ['protocol.capability_missing', { capability: 'chat.history.v1' }, 'refused-old-machine', { named: 'no', machine: '' }],
  ['agent.not_found', { agent_id: 'a' }, 'refused-agent-gone', { named: 'no', machine: '' }],
  ['chat.history_unavailable', {}, 'chat-archive-unavailable', {}],
] as const)('tells %s as what it is', async (code, params, key, args) => {
  await act(async () => root.render(<EarlierChat trigger={trigger} close={() => {}}
    load={async () => { throw new CommandError(code, params as Record<string, string>); }} />));
  const status = document.querySelector('[role=dialog] [role=status]')?.textContent;
  expect(status).toBe(t(key, args));
  if (key !== 'chat-archive-unavailable') expect(status).not.toBe(t('chat-archive-unavailable'));
});
