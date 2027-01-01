import type { ReactNode } from 'react';
import { t } from '../i18n';
import { PROMPT_UNSURE, QUEUE_DROPPED, type ChatLine } from '../net/chat';
import { UserText } from './ChatEntry';

/** F519067: what a prompt that waited behind a turn said, when the node dropped it without the person (its machine restarted, its
 *  agent ended, it could not be sent): the node's `adapter.queue_dropped` notice of that one prompt carries its words in its text,
 *  `cut` when they were cut at the entry's size and `images` with how many images it carried, which are not kept. A prompt of images
 *  alone has no words, only its images to say lost. A notice without either (an older node, or a drop the person made) gives nothing.
 *  The words come back as the node kept them: redacted, a secret replaced by its mark.
 *  t-17018: `adapter.prompt_unsure` has the same shape for a prompt nobody knows the end of; it is never called not sent. */
export function droppedWords(line: ChatLine): { id: number; words: string; cut: boolean; images: number; unsure: boolean } | undefined {
  const unsure = line.code === PROMPT_UNSURE;
  if (line.kind !== 'notice' || !(unsure || line.code === QUEUE_DROPPED)) return undefined;
  const id = Number(line.params?.entries);
  const counted = Number(line.params?.images ?? 0);
  const images = Number.isSafeInteger(counted) && counted > 0 ? counted : 0;
  if (!line.text && !images) return undefined;
  return { id: Number.isSafeInteger(id) ? id : 0, words: line.text, cut: line.params?.cut === 'true', images, unsure };
}

/** The words back in the composer: into an empty box as they are; after a draft, never over it, with an empty line between. */
export const withWordsBack = (draft: string, words: string): string => (draft.trim() ? `${draft.replace(/\s+$/, '')}\n\n${words}` : words);

/** The notice of a dropped prompt with its words: drawn as the person's own message marked "Not sent" (unless the window still holds
 *  that message, which shows them already), what was not kept, and "Send again", which puts the words back in the composer for the
 *  person to send (only where they can send: never for a viewer or an earlier conversation). An unsure send keeps its words too when
 *  the original entry is outside the page, with its uncertainty notice and no "Not sent" mark. */
export function DroppedPrompt({ line, held, onSendAgain, children }: { line: ChatLine; held: boolean; onSendAgain?: (words: string) => void; children: ReactNode }) {
  const d = droppedWords(line);
  if (!d) return <>{children}</>;
  return (
    <div className="flex min-w-0 flex-col gap-1" data-dropped-prompt>
      {children}
      {!held && d.words && <UserText line={{ ...line, role: 'user', kind: 'text', code: undefined, params: undefined, text: d.words }} state={d.unsure ? undefined : 'not-sent'} />}
      {d.cut && <p className="m-0 self-end text-xs text-muted" data-dropped-cut>{t('chat-not-sent-cut')}</p>}
      {d.images > 0 && <p className="m-0 self-end text-xs text-muted" data-dropped-images>{t('chat-not-sent-images', { count: d.images })}</p>}
      {onSendAgain && d.words && (
        <button type="button" className="kit-btn kit-btn--ghost self-end min-h-11" data-send-again onClick={() => onSendAgain(d.words)}>
          {t('chat-send-again')}
        </button>
      )}
    </div>
  );
}
