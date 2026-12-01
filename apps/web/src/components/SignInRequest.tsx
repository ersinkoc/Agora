import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { plainText } from '../net/agentKinds';
import { visible } from '../net/hidden';
import { kindWords } from '../net/view';
import { signInErrorKey, type PendingSignIn, type SignInMethodV, type SignInOutcome } from '../net/signIn';
import { Icon } from './Icon';
import { Button } from './kit';

// t-606 (ADR-0092 decision 4, option A): an ACP agent a person started could not start because nobody signed it in on that machine. Its
// machine keeps the start and says how the agent signs in; the owner picks one of those ways, this device signs the choice, and the
// machine signs the agent in and starts it. Nothing runs before the owner picks, and only the owner's window shows the card.
export function SignInRequest({ request, machine, agentName, outcome, onSignIn, onLater, inline }: {
  request: PendingSignIn;
  machine: string;
  /** The kind's name as its machine lists it; the kind's id in words when the window does not know it. */
  agentName?: string;
  /** How the sign-in this card started ended, once the machine says so. */
  outcome?: SignInOutcome;
  /** Signs and sends the choice; resolves to a refusal's error code, or undefined when the machine took it. */
  onSignIn: (method: SignInMethodV) => Promise<string | undefined>;
  onLater: () => void;
  /** Shown in place (the gallery) instead of floating over the window. */
  inline?: boolean;
}) {
  const [state, setState] = useState<'idle' | 'busy' | 'sent'>('idle');
  const [failure, setFailure] = useState<string>();
  const busyRef = useRef(false);
  const live = useRef(true);
  useEffect(() => { live.current = true; return () => { live.current = false; }; }, []);
  const key = `${request.node}/${request.agentId}`;
  useEffect(() => { busyRef.current = false; setState('idle'); setFailure(undefined); }, [key]);
  const agent = visible(agentName || kindWords(request.kind || 'agent'));
  const choose = async (m: SignInMethodV) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setState('busy');
    setFailure(undefined);
    try {
      const refused = await onSignIn(m);
      if (!live.current) return;
      if (refused) { setFailure(signInErrorKey(refused)); setState('idle'); } else setState('sent');
    } catch {
      if (live.current) { setFailure(signInErrorKey(undefined)); setState('idle'); }
    } finally {
      busyRef.current = false;
    }
  };
  const ended = state === 'sent' ? outcome : undefined;
  return (
    <section role="dialog" aria-labelledby={`sign-in-${key}`} data-sign-in={key}
      className={`${inline ? 'w-full max-w-[26rem] ' : 'fixed bottom-4 end-4 z-40 w-[min(26rem,calc(100vw-2rem))] '}grid gap-3 rounded-m border border-line bg-surface-1 p-4 shadow-card`}>
      <div className="flex items-start gap-2">
        <Icon name="key" className="mt-0.5 size-4 text-accent" />
        <h2 id={`sign-in-${key}`} className="m-0 flex-1 text-sm font-semibold tracking-normal text-ink normal-case">
          {t('sign-in-title', { agent, machine: visible(machine) })}
        </h2>
      </div>
      {ended ? (
        <p role="status" className={`m-0 text-[0.8125rem] ${ended === 'started' ? 'text-ink' : 'text-danger'}`}>{t(`sign-in-ended-${ended}`, { agent })}</p>
      ) : state === 'sent' ? (
        <p role="status" className="m-0 text-[0.8125rem] text-ink">{t('sign-in-running', { machine: visible(machine) })}</p>
      ) : (
        <>
          <p className="m-0 text-xs text-muted">{t('sign-in-explain')}</p>
          <ul className="m-0 grid list-none gap-2 p-0">
            {request.methods.map((m) => (
              <li key={m.id} className="flex items-center gap-3 rounded-s border border-line px-3 py-2">
                <span className="grid min-w-0 flex-1">
                  <span className="truncate text-[0.8125rem] font-medium text-ink">{plainText(m.name, 60)}</span>
                  {m.description && <span className="text-xs text-muted">{plainText(m.description, 120)}</span>}
                </span>
                <Button variant="primary" disabled={state === 'busy'} onClick={() => void choose(m)}>{t('sign-in-action')}</Button>
              </li>
            ))}
          </ul>
        </>
      )}
      {failure && <p role="alert" className="m-0 text-danger">{t(failure)}</p>}
      <div className="flex justify-end gap-2">
        <Button disabled={state === 'busy'} onClick={onLater}>{t(ended || state === 'sent' ? 'sign-in-close' : 'sign-in-later')}</Button>
      </div>
    </section>
  );
}
