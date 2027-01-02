import { useEffect, useMemo } from 'react';
import { Icon } from '../components/Icon';
import { ReviewDetail } from '../components/ReviewDetail';
import { t } from '../i18n';
import { reviewQueue } from '../net/homeQueue';
import type { BoardModel } from '../net/view';
import { PhoneShell } from './PhoneScreen';

/** One report that waits for the person (`#/home/review/<task>`, the window's own address, t-19180): the page the window's Home has for it,
 *  with its Accept and Return to Backlog. One decided here or elsewhere leads back to Home, where the next one is; while the link is down a
 *  report this window does not hold may still come, so the page stays. */
export function PhoneReview({ id, boards, link }: { id: string; boards: readonly BoardModel[]; link: 'connecting' | 'live' | 'offline' }) {
  const entry = useMemo(() => reviewQueue(boards).find((r) => r.task.id === id), [boards, id]);
  const gone = !entry && link === 'live';
  // Replaced, so Back does not lead to a page that is no more.
  useEffect(() => { if (gone) window.location.replace('#/'); }, [gone]);
  const back = t('phone-back-home');
  return <PhoneShell label={t('board-review-label')} waitForView top={<>
    <a className="phone-iconbtn" href="#/" aria-label={back} title={back}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></a>
    <h1 className="phone-title">{t('board-review-label')}</h1>
  </>}>
    {entry && <div className="phone-details" data-phone-review=""><ReviewDetail entry={entry} bare /></div>}
  </PhoneShell>;
}
