import { t } from '../i18n';
import { noticeMessage, type ChatLine } from '../net/chat';
import { CodeDetails } from './CodeDetails';

export function NoticeWords({ line }: { line: ChatLine }) {
  return noticeMessage(line, t) ?? <>{t('notice-other')} <CodeDetails code={line.code ?? ''} /></>;
}
