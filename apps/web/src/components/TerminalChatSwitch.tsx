// ADR-0168 (t-5520 S3b): a terminal agent shown full size (the Focus page, the phone) switches between its Terminal and its Conversation,
// read from the session file its tool writes, where the window offers one (`offersTranscript`). Switching restarts and resizes nothing.
import { Icon } from './Icon';
import { t } from '../i18n';

export type TerminalChatView = 'terminal' | 'chat';

export function TerminalChatSwitch({ view, onView }: { view: TerminalChatView; onView: (view: TerminalChatView) => void }) {
  return (
    <span role="group" aria-label={t('pane-views')} className="pane-views" data-terminal-chat-switch="">
      {(['terminal', 'chat'] as const).map((v) => (
        <button key={v} type="button" className="pane-head__btn" aria-pressed={view === v} data-view={v} onClick={() => onView(v)}>
          <Icon name={v === 'chat' ? 'chat' : 'terminal'} className="size-3.5 flex-none" />
          <span className="pane-head__word">{t(v === 'chat' ? 'chat-log' : 'focus-terminal')}</span>
        </button>
      ))}
    </span>
  );
}
