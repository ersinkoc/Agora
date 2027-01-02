import { useEffect, useMemo, useRef } from 'react';
import { Icon } from '../components/Icon';
import { ReviewDetail } from '../components/ReviewDetail';
import { t } from '../i18n';
import { reviewQueue } from '../net/homeQueue';
import type { BoardModel } from '../net/view';
import { PhoneShell } from './PhoneScreen';

const COMING_MS = 5000;

/** One report that waits for the person (`#/home/review/<task>`, the window's own address, t-19180): the page the window's Home has for it,
 *  with its Accept and Return to Backlog. One decided here or elsewhere leads back to Home, where the next one is. A report not seen yet may
 *  still come: while the link is down the page stays, and once it is up a large board's rows can follow the snapshot, so a task no board
 *  holds yet is waited for a little. */
export function PhoneReview({ id, boards, link }: { id: string; boards: readonly BoardModel[]; link: 'connecting' | 'live' | 'offline' }) {
  const entry = useMemo(() => reviewQueue(boards).find((r) => r.task.id === id), [boards, id]);
  const gone = !entry && link === 'live';
  const known = useMemo(() => boards.some((board) => board.tasks.some((task) => task.id === id)), [boards, id]);
  const seen = useRef<string>(undefined);
  useEffect(() => { if (entry) seen.current = id; }, [entry, id]);
  useEffect(() => {
    if (!gone) return;
    // Replaced, so Back does not lead to a page that is no more.
    const timer = setTimeout(() => window.location.replace('#/'), known || seen.current === id ? 0 : COMING_MS);
    return () => clearTimeout(timer);
  }, [gone, known, id]);
  const back = t('phone-back-home');
  return <PhoneShell label={t('board-review-label')} waitForView top={<>
    <a className="phone-iconbtn" href="#/" aria-label={back} title={back}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></a>
    <h1 className="phone-title">{t('board-review-label')}</h1>
  </>}>
    {entry ? <div className="phone-details" data-phone-review=""><ReviewDetail entry={entry} bare /></div>
      : !known && <p role="status" className="p-4 text-sm text-muted">{t('board-task-loading')}</p>}
  </PhoneShell>;
}
