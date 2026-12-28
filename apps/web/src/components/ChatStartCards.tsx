import { useContext } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import type { BoardTaskModel } from '../net/view';
import { startCards } from '../net/waitingCards';
import { WindowBoardsContext } from './boardContexts';
import { WaitingCards } from './WaitingCards';

const TITLE_IN_REQUEST = 200;

/** The request a card puts into the box: its number and its title on one line, hidden characters written out. The title is another's words:
 *  the person reads it in the box before anything is sent. */
export function cardRequest(task: Pick<BoardTaskModel, 'taskId' | 'title'>): string {
  const title = Array.from(visibleText(task.title).replace(/\s+/g, ' ').trim());
  const id = visible(task.taskId ?? '');
  if (title.length === 0) return t('chat-start-request-untitled', { id });
  return t('chat-start-request', { id, title: title.length > TITLE_IN_REQUEST ? `${title.slice(0, TITLE_IN_REQUEST - 1).join('')}…` : title.join('') });
}

/** t-16175: up to four of the project's waiting cards on an empty conversation's page. A press only hands the request to the message box:
 *  nothing is sent and nothing is claimed. Without such a card it draws nothing. */
export function ChatStartCards({ agent, onPick }: { agent: AgentTileModel; onPick: (request: string) => void }) {
  const cards = startCards(useContext(WindowBoardsContext), agent);
  if (cards.length === 0) return null;
  return <section aria-label={t('chat-start-cards')} className="my-2 w-full min-w-0" data-chat-empty-cards="">
    <p aria-hidden className="m-0 mb-1.5 text-xs text-muted">{t('chat-start-cards')}</p>
    <div className="overflow-hidden rounded-m border border-line bg-surface-1 text-sm">
      <WaitingCards cards={cards} pick={{ label: (title) => t('chat-start-card', { title }), run: (task) => onPick(cardRequest(task)) }} />
    </div>
  </section>;
}
