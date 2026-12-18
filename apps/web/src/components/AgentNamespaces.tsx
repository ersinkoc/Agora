// ADR-0151 (t-10724): on a machine whose confined agents get no user and mount namespace of their own, they share the machine's
// shared memory and terminals, and the machine's card says so, with why and, for the owner, the one command to run as administrator
// when the machine knows it (the window runs nothing; agentNamespaces.ts keeps only the two commands). Nothing when they do get one,
// or when the machine does not say (an older one, a system other than Linux).
import { t } from '../i18n';
import { Callout, CopyChip } from './kit';
import { isolated } from './pairChoice';
import type { MachineModel } from '../net/view';

/** Each reason the window has words for; another (a newer node's) is said in general words. */
const REASONS: Record<string, string> = {
  profile_moved: 'agent-namespaces-profile-moved',
  userns_restricted: 'agent-namespaces-userns-restricted',
  userns_disabled: 'agent-namespaces-userns-disabled',
  max_user_namespaces: 'agent-namespaces-max-user-namespaces',
  mount_refused: 'agent-namespaces-mount-refused',
  unavailable: 'agent-namespaces-unavailable',
};

export function AgentNamespacesNotice({ m }: { m: Pick<MachineModel, 'name' | 'agentNamespaces'> }) {
  const word = m.agentNamespaces;
  if (!word || word.code === 'on') return null;
  return <div data-agent-namespaces={word.code}>
    <Callout tone="info" icon="shieldOff" title={t('agent-namespaces-title', { name: isolated(m.name) })}>
      <span className="grid gap-1.5 text-xs">
        <span>{t(Object.hasOwn(REASONS, word.code) ? REASONS[word.code]! : 'agent-namespaces-other')}</span>
        {word.fix
          ? <><CopyChip text={word.fix} label={t('agent-namespaces-copy-label')} oneLine /><span>{t('agent-namespaces-restart')}</span></>
          : <span>{t('agent-namespaces-doctor')}</span>}
      </span>
    </Callout>
  </div>;
}
