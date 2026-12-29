// t-17060: Needs you in the side panel lists requests, not reports in Review, yet it must not say that all is calm while one waits. One
// line says how many and leads to the first, on Home, where they are read and decided.
import { useContext, useEffect, useMemo, useState } from 'react';
import { t } from '../i18n';
import { reviewQueue, type ReviewEntry } from '../net/homeQueue';
import type { BoardModel } from '../net/view';
import { BoardReviewContext, reviewMayDecide } from './BoardReview';
import { Icon } from './Icon';

/** The reports the person may decide here (a frozen board, or one this window cannot read or sign for, is left to its Board). */
export function useReviews(boards: readonly BoardModel[]): ReviewEntry[] {
  const api = useContext(BoardReviewContext);
  return useMemo(() => reviewQueue(boards).filter((r) => reviewMayDecide(api, r.board.writer?.id, r.board.frozen)), [boards, api]);
}

export function ReviewsWait({ reviews, stale }: { reviews: readonly ReviewEntry[]; stale?: boolean }) {
  // A disconnect removes the decision API. Keep only the count, never an old report or a link into it.
  const [last, setLast] = useState(0);
  const count = reviews.length;
  useEffect(() => { if (!stale) setLast(count); }, [count, stale]);
  if (stale) return last ? <p className="m-0 text-caption text-muted" data-reviews-last="">{t('attention-reviews-last', { count: last })}</p> : null;
  const first = reviews[0];
  return first ? <a className="ide-row gap-2 border border-line px-3 py-2 text-ink" href={`#/home/review/${encodeURIComponent(first.task.id)}`} data-reviews-wait="">
    <Icon name="check" className="size-4 flex-none text-muted" /><span className="min-w-0 flex-1 wrap-anywhere">{t('attention-reviews', { count: reviews.length })}</span></a> : null;
}
