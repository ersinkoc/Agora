import { Suspense, useEffect, useRef, useState } from 'react';
import { lazyPart, PartBoundary } from './UpdatedNotice';
import { t } from '../i18n';
import { plainText } from '../net/agentKinds';
import { visible } from '../net/hidden';
import { kindWords } from '../net/view';
import { isTerminalMethod, signInErrorWords, type PendingSignIn, type SignInMethodV, type SignInOutcome } from '../net/signIn';
import type { TerminalSource } from '../terminal/source';
import { Icon } from './Icon';
import { Button } from './kit';

// Loaded on demand, as everywhere else: a static import would pull the terminal (xterm) into the first page every window loads.
const TerminalView = lazyPart(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

// t-606 (ADR-0092 decision 4, option A): an ACP agent a person started could not start because nobody signed it in on that machine. Its
// machine keeps the start and says how the agent signs in; the owner picks one of those ways, this device signs the choice, and the
// machine signs the agent in and starts it. Nothing runs before the owner picks, and only the owner's window shows the card.
export function SignInRequest({ request, machine, agentName, outcome, onSignIn, onLater, inline, terminal }: {
  request: PendingSignIn;
  machine: string;
  /** The kind's name as its machine lists it; the kind's id in words when the window does not know it. */
  agentName?: string;
  /** How the sign-in this card started ended, once the machine says so. */
  outcome?: SignInOutcome;
  /** Signs and sends the choice; resolves to a refusal's error code, or, when the machine took it, the terminal a terminal method runs
   *  in (empty for the others). */
  onSignIn: (method: SignInMethodV) => Promise<{ code?: string; params?: Record<string, string>; terminalId?: string }>;
  /** t-606 step B: a terminal of that machine, to show a terminal method's sign-in in the card (the person types there). */
  terminal?: (terminalId: string) => TerminalSource;
  onLater: () => void;
  /** Shown in place (the gallery) instead of floating over the window. */
  inline?: boolean;
}) {
  const [state, setState] = useState<'idle' | 'busy' | 'sent'>(request.terminalId ? 'sent' : 'idle');
  const [failure, setFailure] = useState<string>();
  // A terminal method's terminal: the machine's answer, or after a reload the snapshot's.
  const [terminalId, setTerminalId] = useState<string | undefined>(request.terminalId);
  const busyRef = useRef(false);
  const reqGen = useRef(0);
  const live = useRef(true);
  useEffect(() => { live.current = true; return () => { live.current = false; reqGen.current++; }; }, []);
  const key = `${request.node}/${request.agentId}`;
  useEffect(() => { reqGen.current++; busyRef.current = false; setState(request.terminalId ? 'sent' : 'idle'); setFailure(undefined); setTerminalId(request.terminalId); }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const agent = visible(agentName || kindWords(request.kind || 'agent'));
  const choose = async (m: SignInMethodV) => {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = reqGen.current;
    setState('busy');
    setFailure(undefined);
    try {
      const r = await onSignIn(m);
      if (!live.current || reqGen.current !== gen) return;
      if (r.code) { setFailure(signInErrorWords(r.code, r.params, machine || undefined)); setState('idle'); } else { setTerminalId(r.terminalId || undefined); setState('sent'); }
    } catch {
      if (live.current && reqGen.current === gen) { setFailure(signInErrorWords(undefined)); setState('idle'); }
    } finally {
      if (reqGen.current === gen) busyRef.current = false;
    }
  };
  const ended = state === 'sent' ? outcome : undefined;
  return (
    <section role="dialog" aria-labelledby={`sign-in-${key}`} data-sign-in={key}
      className={`${inline ? 'w-full max-w-[26rem] ' : 'fixed bottom-4 end-4 z-40 max-h-[calc(100dvh-2rem)] overflow-auto grid-cols-1 wrap-anywhere w-[min(26rem,calc(100vw-2rem))] '}grid gap-3 rounded-m border border-line bg-surface-1 p-4 shadow-card`}>
      <div className="flex items-start gap-2">
        <Icon name="key" className="mt-0.5 size-4 text-accent" />
        <h2 id={`sign-in-${key}`} className="m-0 flex-1 text-sm font-semibold tracking-normal text-ink normal-case">
          {t('sign-in-title', { agent, machine: visible(machine) })}
        </h2>
      </div>
      {ended ? (
        <p role="status" className={`m-0 text-[0.8125rem] ${ended === 'started' ? 'text-ink' : 'text-danger'}`}>{t(`sign-in-ended-${ended}`, { agent })}</p>
      ) : state === 'sent' && terminalId && terminal ? (
        <div className="grid gap-2">
          <p role="status" className="m-0 text-[0.8125rem] text-ink">{t('sign-in-running-terminal', { machine: visible(machine) })}</p>
          <div className="h-64 min-h-0 overflow-hidden rounded-s border border-line" data-sign-in-terminal>
            <PartBoundary><Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
              <TerminalView source={terminal(terminalId)} label={t('sign-in-terminal-label', { agent })} agent={agent} places={{ machine: visible(machine) }} />
            </Suspense></PartBoundary>
          </div>
        </div>
      ) : state === 'sent' ? (
        <p role="status" className="m-0 text-[0.8125rem] text-ink">{t('sign-in-running', { machine: visible(machine) })}</p>
      ) : (
        <>
          <p className="m-0 text-xs text-muted">{t('sign-in-explain')}</p>
          <ul className="@container/ways m-0 grid list-none gap-2 p-0">
            {request.methods.map((m) => (
              <li key={m.id} className="flex @max-[16.9rem]/ways:flex-wrap items-center gap-3 rounded-s border border-line px-3 py-2">
                <span className="grid min-w-0 flex-1 @max-[16.9rem]/ways:basis-[7rem]">
                  <span className="truncate @max-[16.9rem]/ways:whitespace-normal @max-[16.9rem]/ways:wrap-anywhere text-[0.8125rem] font-medium text-ink">{plainText(m.name, 60)}</span>
                  {m.description && <span className="text-xs text-muted">{plainText(m.description, 120)}</span>}
                  {isTerminalMethod(m) && <span className="text-xs text-muted" data-sign-in-runs>
                    {t(m.envNames.length ? 'sign-in-terminal-runs-vars' : 'sign-in-terminal-runs', {
                      args: plainText(m.args.join(' '), 120), vars: plainText(m.envNames.join(', '), 120),
                    })}</span>}
                </span>
                <Button variant="primary" className="h-auto min-h-8 max-w-full py-1 whitespace-normal wrap-anywhere pointer-coarse:min-h-11" disabled={state === 'busy'} onClick={() => void choose(m)}>{t('sign-in-action')}</Button>
              </li>
            ))}
          </ul>
        </>
      )}
      {failure && <p role="alert" className="m-0 text-danger">{failure}</p>}
      <div className="flex justify-end gap-2">
        <Button disabled={state === 'busy'} onClick={onLater}>{t(ended || state === 'sent' ? 'sign-in-close' : 'sign-in-later')}</Button>
      </div>
    </section>
  );
}
