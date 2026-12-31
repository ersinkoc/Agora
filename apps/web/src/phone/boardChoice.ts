// Which of a project's boards the phone shows: read by its Projects page, and written by what leads to one board of a project (Open flow).
import { boardKey, type BoardModel } from '../net/view';
import { sameProject } from '../terminal/typingGrant';

export const PHONE_BOARD_KEY = 'agora.shell.board.last';
// The window reads that key as a project's id. Which of a project's boards it was (the shared one or a machine's own) the phone keeps
// beside it, the last chosen first and one a project, so that a reload, a link and Back come to the board they left (t-16326).
const PHONE_BOARDS_KEY = 'agora.phone.boards';
const BOARDS_KEPT = 50;
export function chosenBoards(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(PHONE_BOARDS_KEY) ?? '[]');
    return Array.isArray(kept) ? kept.filter((id): id is string => typeof id === 'string').slice(0, BOARDS_KEPT) : [];
  } catch { return []; }
}
export function phoneBoardId(board: BoardModel) {
  return board.writer ? boardKey(board) : board.projectId;
}

/** Keeps `next` as the board of its project the phone opens, and gives the list as it is now kept (`exact`: as it was). */
export function keepPhoneBoard(next: BoardModel, boards: readonly BoardModel[], exact: readonly string[] = chosenBoards()): string[] {
  const others = exact.filter((id) => !boards.some((b) => phoneBoardId(b) === id && sameProject(b.projectId, next.projectId)));
  const now = [phoneBoardId(next), ...others].slice(0, BOARDS_KEPT);
  try { localStorage.setItem(PHONE_BOARD_KEY, next.projectId); localStorage.setItem(PHONE_BOARDS_KEY, JSON.stringify(now)); } catch { /* holds for this visit */ }
  return now;
}
