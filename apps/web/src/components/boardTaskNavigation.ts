import { createContext } from 'react';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { sameProject } from '../terminal/typingGrant';

export type TaskContextAction = 'conversation' | 'files' | 'history';
export type TaskContextTarget = { projectId: string; taskId: string; agentId: string };
export type TaskContextActions = Partial<Record<TaskContextAction, (target: TaskContextTarget) => boolean>>;

export const BoardTaskNavigation = createContext<TaskContextActions>({});

export function canOpenTaskContext(context: BoardTaskModel['context'], action: TaskContextAction): boolean {
  if (!context?.online) return false;
  if (action === 'conversation') return context.conversation;
  if (action === 'history') return !!context.branch;
  return true;
}

export function currentTaskTarget(boards: readonly BoardModel[], target: TaskContextTarget, action: TaskContextAction): boolean {
  const task = boards.find(board => sameProject(board.projectId, target.projectId))?.tasks.find(task => task.id === target.taskId);
  return task?.context?.agentId === target.agentId && canOpenTaskContext(task.context, action);
}
