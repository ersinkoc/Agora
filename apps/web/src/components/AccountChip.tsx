// ADR-0134 decision 4 (M3.10): which of its machine's accounts an agent runs under, by the owner's label. Only the owner's window gets
// the account at all; the label comes from the machine's own list (asked for once), and until it is known the chip says "an account".
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { useAccountLabel } from '../net/accounts';

export function AccountChip({ agent, nested }: { agent: Pick<AgentTileModel, 'account' | 'machineId' | 'kind'>; nested?: boolean }) {
  const label = useAccountLabel(agent.machineId ?? '', agent.kind ?? '', agent.account);
  if (!agent.account) return null;
  const text = label ? t('agent-account', { label }) : t('agent-account-unnamed');
  const props = nested ? { title: text } : { tabIndex: 0, 'data-tip': text };
  return (
    <span role="img" aria-label={text} data-account={agent.account} className="tip ide-chip w-fit max-w-48 flex-none self-center justify-self-start" {...props}>
      <span aria-hidden className="truncate">{text}</span>
    </span>
  );
}
