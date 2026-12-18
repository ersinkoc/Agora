import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { Icon } from './Icon';

interface ToolLogin {
  kind: string;
  name: string;
  login: agora.v1.IAgentDefaultLoginResult | undefined;
}
export interface LoginMachine {
  id: string;
  name: string;
  online: boolean;
  supported: boolean;
}
interface LoginAccess {
  // A stable value so unrelated fleet events do not repeat signed queries.
  inventory: string;
  read: (node: string) => Promise<ToolLogin[] | undefined>;
}
export const DefaultLoginAccess = createContext<LoginAccess | undefined>(undefined);

const REFRESH_MS = 5 * 60_000;
const STATUS = agora.v1.AccountStatus;

export function DefaultLoginsSection() {
  const access = useContext(DefaultLoginAccess);
  return access ? <DefaultLogins inventory={access.inventory} read={access.read} /> : null;
}

function DefaultLogins({ inventory, read }: LoginAccess) {
  const machines = useMemo(() => JSON.parse(inventory) as LoginMachine[], [inventory]);
  const [results, setResults] = useState<{ read: LoginAccess['read']; inventory: string; byNode: Map<string, ToolLogin[] | undefined> }>();
  useEffect(() => {
    let current = true;
    const available = machines.filter((machine) => machine.online && machine.supported);
    let refreshing = false;
    const refresh = async () => {
      // A slow batch already owns the four workers; a timer tick must not start another batch.
      if (refreshing) return;
      refreshing = true;
      let next = 0;
      const worker = async () => {
        while (current) {
          const machine = available[next++];
          if (!machine) return;
          const { id } = machine;
          const result = await read(id).catch(() => undefined);
          if (!current) return;
          setResults((previous) => ({
            read,
            inventory,
            byNode: new Map([...(previous?.read === read && previous.inventory === inventory ? previous.byNode : []), [id, result]]),
          }));
        }
      };
      try {
        await Promise.all(Array.from({ length: Math.min(available.length, 4) }, worker));
      } finally {
        refreshing = false;
      }
    };
    void refresh();
    const timer = available.length ? setInterval(() => { void refresh(); }, REFRESH_MS) : undefined;
    return () => { current = false; clearInterval(timer); };
  }, [inventory, machines, read]);
  const answers = results?.read === read && results.inventory === inventory ? results.byNode : undefined;
  if (!machines.length) return null;
  // One of Usage's cards (shell/places/usage/usage.css), under All plans' tokens and contexts (t-10475).
  return <section className="shell-usage__card" aria-label={t('usage-default-logins-title')} data-default-logins="">
    <header className="shell-usage__cardhead"><h3><Icon name="key" className="size-4" />{t('usage-default-logins-title')}</h3></header>
    <ul className="m-0 list-none divide-y divide-line p-0">
      {machines.map((machine) => {
        const tools = machine.online && machine.supported ? answers?.get(machine.id) : undefined;
        const status = !machine.online ? 'usage-default-login-offline'
          : !machine.supported || tools?.length === 0 ? 'usage-default-login-unavailable'
          : !answers?.has(machine.id) ? 'usage-default-login-checking'
          : 'usage-default-login-unknown';
        return <li key={machine.id} className="grid min-w-0 gap-0.5 py-1.5">
          <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
            <span className="min-w-0 truncate text-sm font-medium">{visible(machine.name)}</span>
            {!tools?.length && <span className="text-xs text-muted">{t(status)}</span>}
          </div>
          {tools?.map((tool) => <LoginRow key={tool.kind} tool={tool} />)}
        </li>;
      })}
    </ul>
  </section>;
}

function LoginRow({ tool }: { tool: ToolLogin }) {
  const { login } = tool;
  const email = login?.status === STATUS.ACCOUNT_STATUS_READY ? login.email : undefined;
  const status = login?.status === STATUS.ACCOUNT_STATUS_UNAVAILABLE ? 'usage-default-login-unavailable'
    : login?.status === STATUS.ACCOUNT_STATUS_NEEDS_LOGIN ? 'usage-default-login-signed-out'
    : login?.status === STATUS.ACCOUNT_STATUS_READY ? 'usage-default-login-ready'
    : 'usage-default-login-unknown';
  return <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
    <span className="min-w-0 truncate text-xs text-muted">{visible(tool.name)}</span>
    {email ? <bdi className="min-w-0 break-all text-sm text-ink">{visible(email)}</bdi>
      : <span className="text-xs text-muted">{t(status)}</span>}
  </div>;
}
