// ADR-0145: Helper's first message was typed into a terminal agent's input box but could not be confirmed there, so it was not entered
// (`agent.blocked`, `reason = typed`). It is not sent again; the agent's pane says where it is, in neutral words.
import { t } from '../i18n';
import { firstMessageLeft, useInstructionVersion } from '../readyAgent/instruction';

export function FirstMessageLeft({ agentKey }: { agentKey: string }) {
  useInstructionVersion();
  if (!firstMessageLeft(agentKey)) return null;
  return <p role="note" data-first-message-left="" className="m-0 border-b border-line bg-surface-1 px-3 py-1 text-caption text-muted">{t('ready-first-typed')}</p>;
}
