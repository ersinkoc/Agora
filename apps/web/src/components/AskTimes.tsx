import { useEffect, useState } from 'react';
import { t } from '../i18n';
import { agoShort, leftShort } from '../net/time';
import type { ApprovalModel } from '../net/view';

// t-4156 (docs/ux/shell-chrome.md, Needs you): how long a request has waited and how long it has left, "4 min · 2 min left". The wait is
// from when the agent asked (`requestedAtMs`, the machine's clock; none when unknown), the rest until it expires (`expiresAtMs`; 0 means
// it does not). In its last minute the rest is in the needs colour, counted in seconds.
const LAST_MINUTE_MS = 60_000;

export interface AskTimesText { waited?: string; left?: string; lastMinute: boolean }

export function askTimes(x: Pick<ApprovalModel, 'requestedAtMs' | 'expiresAtMs'>, now: number): AskTimesText {
  const waited = x.requestedAtMs && x.requestedAtMs > 0 ? agoShort(Math.min(x.requestedAtMs, now), now) : undefined;
  const rest = x.expiresAtMs > 0 ? x.expiresAtMs - now : undefined;
  const left = rest !== undefined && rest > 0 ? t('ask-time-left', { time: leftShort(rest) }) : undefined;
  return { waited, left, lastMinute: rest !== undefined && rest > 0 && rest <= LAST_MINUTE_MS };
}

// Its own clock: each second in the last minute and a half, else each 15 s (a minute's figure is never more than 15 s behind).
function useAskClock(expiresAtMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  const soon = expiresAtMs > 0 && expiresAtMs - now <= 90_000 && expiresAtMs > now;
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), soon ? 1000 : 15_000);
    return () => clearInterval(id);
  }, [soon]);
  return now;
}

/** The times of `x`, kept current by the same clock (t-4418: Needs you's page says them in its own words). */
export function useAskTimes(x: Pick<ApprovalModel, 'requestedAtMs' | 'expiresAtMs'>): AskTimesText {
  return askTimes(x, useAskClock(x.expiresAtMs));
}

/** The short line itself; nothing when neither time is known. `as` is `p` under a card's title and `span` at a row's end. `lead` goes
 *  before it only when it is drawn (the phone's " · " after a machine, t-4419), so a missing time leaves no separator. `asked` says the
 *  wait as Needs you does, "asked 8 min ago" (t-4479), where the line is read on its own rather than in a row of times. */
export function AskTimes({ approval, as: Tag = 'span', className, lead, asked }: {
  approval: Pick<ApprovalModel, 'requestedAtMs' | 'expiresAtMs'>;
  lead?: string;
  asked?: boolean;
  as?: 'span' | 'p';
  className?: string;
}) {
  const now = useAskClock(approval.expiresAtMs);
  const times = askTimes(approval, now);
  const { left, lastMinute } = times;
  const waited = times.waited && asked ? t('needs-asked-ago', { time: times.waited }) : times.waited;
  if (!waited && !left) return null;
  return <>{lead}<Tag className={className} data-ask-times="">
    {waited}{waited && left ? ' · ' : ''}{left && <span className={lastMinute ? 'text-needs-you' : undefined} data-ask-left={lastMinute ? 'last' : ''}>{left}</span>}
  </Tag></>;
}
