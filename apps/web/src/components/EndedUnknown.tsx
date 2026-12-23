import { useEffect, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { isolated } from './pairChoice';
import type { ChatSource } from '../net/chat';
import type { TerminalSource } from '../terminal/source';
import { TerminalHistory } from './TerminalHistory';

/** How long an ended agent's machine gets to say whether it kept a conversation (t-13780). */
export const ASK_CONVERSATION_MS = 3000;

/** t-13780 (F519130, agent-305): an ended agent the window cannot tell as terminal or chat. Its conversation is asked for first: with at
 *  least one entry it is shown (`chat`, read only: the agent has ended), else the terminal's history. Decided once: a list of kinds that
 *  arrives later does not make the page jump once content is shown. Neither ever invites a request. */
export function EndedUnknown({ chat, terminal, away, renderChat }: {
  chat?: ChatSource;
  terminal?: TerminalSource;
  /** The machine's name while it is away: nothing is asked until it is back. */
  away?: string;
  renderChat: () => ReactNode;
}) {
  // 'waiting': the history is shown while entries may still come.
  const [found, setFound] = useState<'asking' | 'waiting' | 'chat'>(chat ? 'asking' : 'waiting');
  useEffect(() => {
    if (!chat || found === 'chat' || away !== undefined) return;
    // The machine's first answer is its snapshot of the conversation (`replace`); entries can follow it. Entries end the asking with the
    // conversation, whenever they come: the one change allowed once the history is shown (agent-305). An empty answer shows the history
    // at once, no answer after the limit; either way the asking goes on in case entries still come (a slow link).
    let done = false;
    let session: { close(): void } | undefined;
    const timer = setTimeout(() => setFound((f) => f === 'asking' ? 'waiting' : f), ASK_CONVERSATION_MS);
    session = chat.connect((lines) => {
      if (done) return;
      if (lines.length === 0) { setFound((f) => f === 'asking' ? 'waiting' : f); return; } // its answer: nothing kept, so far
      done = true;
      clearTimeout(timer);
      session?.close();
      setFound('chat');
    });
    if (done) session.close(); // A local source can answer at once.
    return () => { clearTimeout(timer); if (!done) session?.close(); };
  }, [chat, found === 'chat', away]);
  if (found === 'chat') return renderChat();
  if (found === 'waiting' && terminal) return <TerminalHistory source={terminal} away={away} ended />;
  if (found === 'waiting') return <p className="m-0 p-3 text-sm text-muted" data-ended-unknown="">{t('prompt-closed')}</p>;
  return <p className="m-0 p-3 text-sm text-muted" data-ended-unknown="" role="status">
    {away !== undefined ? t('terminal-past-away', { name: isolated(away) }) : t('chat-older-loading')}
  </p>;
}
