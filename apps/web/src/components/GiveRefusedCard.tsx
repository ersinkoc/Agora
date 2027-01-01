// ADR-0155 Amendment B (t-10723): Needs you's notice that a give the leader made waits for the owner's OK to type into its agent. It is a
// notice the person opens, never a dialog by itself: Allow typing asks the window's usual grant question (`GrantDialog`), which signs
// nothing until its own Allow, and sends the grant only; the leader gives again.
import { AnswerButton } from './AnswerButton';
import { createContext, useContext } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { GRANT_REQUIRED, type GiveRefusalV } from '../net/giveRefused';
import { Button, Callout } from './kit';

/** One notice with the names the view has for it (never names from the event). */
export interface GiveNoticeModel { key: string; refusal: GiveRefusalV; agent: string; machine: string; task?: string }

export interface GiveNoticesUi {
  notices: readonly GiveNoticeModel[];
  /** Opens the grant question; absent where the window cannot sign (a viewer's window, no device key, the link down). */
  onAllow?: (n: GiveNoticeModel) => void;
  onDismiss: (n: GiveNoticeModel) => void;
}

export const GiveNotices = createContext<GiveNoticesUi>({ notices: [], onDismiss: () => {} });

/** How many notices Needs you lists (for the counts beside the requests and the machines asking to join). */
export function useGiveNoticeCount(): number {
  return useContext(GiveNotices).notices.length;
}

export function GiveRefusedCard({ notice, onAllow, onDismiss }: { notice: GiveNoticeModel; onAllow?: () => void; onDismiss: () => void }) {
  const names = { agent: visible(notice.agent), machine: visible(notice.machine) };
  const title = notice.task ? t('give-refused-title', { ...names, title: visible(notice.task) }) : t('give-refused-title-untitled', names);
  const grant = notice.refusal.code === GRANT_REQUIRED;
  return <div className="@container" data-give-refused={notice.key}>
    <Callout tone="needs" icon="keyboard" title={title}
      actions={<>
        {grant && onAllow && <AnswerButton size="sm" variant="primary" onClick={onAllow}>{t('give-refused-allow')}</AnswerButton>}
        <Button size="sm" onClick={onDismiss}>{t('give-refused-dismiss')}</Button>
      </>}>
      {t(grant ? 'give-refused-line' : 'give-refused-other', names)}
    </Callout>
  </div>;
}

/** Every notice, one after the other (Needs you's list in the window and on the phone). */
export function GiveRefusedCards() {
  const ui = useContext(GiveNotices);
  return <>{ui.notices.map((n) => <GiveRefusedCard key={n.key} notice={n} onAllow={ui.onAllow ? () => ui.onAllow?.(n) : undefined} onDismiss={() => ui.onDismiss(n)} />)}</>;
}
