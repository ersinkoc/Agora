// ADR-0173 (t-5974 step 3): what a shared folder has kept too long, beside its count of changed files: files changed while no agent
// holds them, uncommitted for how long, and commits not pushed, past the machine's limit. Data from the folder's machine
// (`WorkspaceHeldChanged`); nothing when it keeps nothing.
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { agoShort } from '../net/time';

export function HeldTooLong({ agent, className = 'kit-tag flex-none', now = Date.now() }: { agent: Pick<AgentTileModel, 'heldTooLong'>; className?: string; now?: number }) {
  const h = agent.heldTooLong;
  if (!h || (h.files <= 0 && h.commits <= 0)) return null;
  const words = [
    ...(h.files > 0
      ? [h.filesSinceMs ? t('held-too-long-files-for', { count: h.files, age: agoShort(h.filesSinceMs, now) }) : t('held-too-long-files', { count: h.files })]
      : []),
    ...(h.commits > 0 ? [t('held-too-long-commits', { count: h.commits })] : []),
  ].join(' · ');
  return <span className={className} data-held-too-long title={`${words}. ${t('held-too-long-title')}`}><span className="truncate">{words}</span></span>;
}
