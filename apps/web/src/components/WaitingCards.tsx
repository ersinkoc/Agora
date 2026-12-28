import type { ReactNode } from 'react';
import { t } from '../i18n';
import { PRIORITIES, priorityKey } from '../net/boardEdit';
import { visibleText } from '../net/untrustedText';
import type { BoardTaskModel } from '../net/view';
import { Tag } from './kit';
import { TaskNumber, taskNumberOf } from './TaskNumber';

/** Rows of cards to start from (`waitingCards`), each with its title and what the place does with it (`action`: a Give button in an agent's
 *  Tasks view). Draws nothing without cards: the place has its own words for that. */
export function WaitingCards({ cards, action }: { cards: readonly BoardTaskModel[]; action: (task: BoardTaskModel, title: string) => ReactNode }) {
  if (cards.length === 0) return null;
  return <ul className="agent-tasks__list" data-waiting-cards="">{cards.map((task) => {
    const title = visibleText(task.title).trim() || t('board-task-untitled');
    const number = taskNumberOf(task.taskId);
    const priority = PRIORITIES.find((p) => p > 0 && p === task.fields?.priority);
    return <li key={task.id} className="agent-task agent-task--offer">
      <span className="agent-task__title min-w-0 flex-1" dir="auto">{title}</span>
      {!!priority && <Tag>{t(priorityKey(priority))}</Tag>}
      {number && <TaskNumber id={number} />}
      {action(task, title)}
    </li>;
  })}</ul>;
}
