import { AnswerButton } from '../components/AnswerButton';
import { useEffect, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { Button } from '../components/kit';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { grantFailureKey } from '../net/useGrantFlow';
import { MIN_RESTORE_MS, grantsChanged, grantsGiven, minutesLeft, stillLost, type ListedGrant, type LostGrant } from './typingGrant';
import type { GiveTypingOk } from './typingOk';

// t-3818 (ADR-0041 Amendment B, C: "After a node restart, the window asks once for the grants it held, in one card"). A machine came back
// without the typing grants it had (typingGrant.ts `lostOnReturn`): one card lists them, each as it was (who, how far, with messages or
// not, the time it had left), and one Allow signs them again with the same scope and commands and the same end, never a later one.
// Not now drops the card for good; it asks once. It floats in a corner and takes no keyboard: a press leaves it where it is, so typing
// into a terminal goes on, and a bar holding keys there types them once the grants are back.

/** One lost grant, by value: its scope, commands and end. */
function lostKey(g: LostGrant): string {
  return `${g.scope}\n${g.expiresAtMs}\n${[...g.commands].sort().join(',')}`;
}

export function TypingRestoreCard({ machine, machineName, lost, nameOf, give, list, onDone, onLater }: {
  /** The machine's id, and its name for the words. */
  machine: string; machineName: string;
  /** The grants to offer again: the person's own (App leaves out other devices'). */
  lost: readonly LostGrant[];
  /** The words for a grant's agent (`agent:<id>`) or project (`project:<id>`). */
  nameOf: (scope: string) => string;
  give: GiveTypingOk;
  /** The machine's grants as it lists them now. */
  list: (machine: string) => Promise<readonly ListedGrant[]>;
  /** Everything was given again, or nothing is left to give. */
  onDone: () => void;
  onLater: () => void;
}) {
  const [now, setNow] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | undefined>();
  // The grants given again so far (by their scope, commands and end): a press after a failure signs only the rest. By value, not by
  // object: the window hands the card new objects for the same grants on each render (t-5452, `ownLost`; agent-205's D1).
  const [given, setGiven] = useState<ReadonlySet<string>>(new Set());
  const inFlight = useRef(false);
  const live = useRef(true);
  const genRef = useRef(0);
  useEffect(() => {
    live.current = true;
    genRef.current++;
    inFlight.current = false;
    setBusy(false);
    setFailed(undefined);
    setGiven(new Set());
    return () => {
      live.current = false;
      genRef.current++;
      inFlight.current = false;
    };
  }, [machine]);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  const rows = lost.filter((g) => !given.has(lostKey(g)) && g.expiresAtMs - now >= MIN_RESTORE_MS);
  const empty = rows.length === 0;
  useEffect(() => { if (empty && !inFlight.current) onDone(); }, [empty, onDone]);
  if (empty) return null;
  const name = visible(machineName);
  const allow = async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    const gen = ++genRef.current;
    const targetMachine = machine;
    setBusy(true);
    setFailed(undefined);
    const done = new Set(given);
    try {
      // What the machine lists now: a grant given again meanwhile (another window, a bar's Allow) is not signed twice.
      grantsChanged(targetMachine);
      const listed = await list(targetMachine);
      if (!live.current || genRef.current !== gen) return;
      for (const g of rows) {
        if (!live.current || genRef.current !== gen) return;
        // Its end as before, never later: the length is what is left of it, less a second for the time signing takes.
        const ttlMs = g.expiresAtMs - Date.now() - 1000;
        if (stillLost(g, listed) && ttlMs >= MIN_RESTORE_MS) await give(targetMachine, { scope: g.scope, commands: g.commands, kind: 'typing', ttlMs });
        if (!live.current || genRef.current !== gen) return;
        done.add(lostKey(g));
      }
    } catch (e) {
      if (live.current && genRef.current === gen) setFailed(grantFailureKey(e));
    } finally {
      if (genRef.current === gen) inFlight.current = false;
      if (done.size > given.size) grantsGiven(targetMachine);
      if (live.current && genRef.current === gen) { setGiven(done); setBusy(false); }
    }
  };
  const row = (g: LostGrant) => {
    const left = minutesLeft(g.expiresAtMs, now);
    const target = t('typing-restore-target', { reach: g.reach, name: g.reach === 'machine' ? name : visible(nameOf(g.scope)) });
    const messages = g.reach !== 'agent' && g.commands.includes('agent.prompt');
    return t(messages ? 'typing-restore-row-messages' : 'typing-restore-row', {
      target, left: t('typing-grant-left', { hours: Math.floor(left / 60), minutes: left % 60 }),
    });
  };
  const id = `typing-restore-${machine}`;
  return (
    <section role="dialog" aria-labelledby={id} data-typing-restore={machine} onMouseDown={(e) => { if ((e.target as HTMLElement).closest('button')) e.preventDefault(); }}
      className="fixed bottom-4 end-4 z-40 grid max-h-[calc(100dvh-2rem)] grid-cols-1 overflow-auto wrap-anywhere w-[min(26rem,calc(100vw-2rem))] gap-3 rounded-m border border-line bg-surface-1 p-4 shadow-card">
      <div className="flex items-start gap-2">
        <Icon name="keyboard" className="mt-0.5 size-4 text-accent" />
        <h2 id={id} className="m-0 flex-1 text-sm font-semibold tracking-normal text-ink normal-case">{t('typing-restore-title', { machine: name })}</h2>
      </div>
      <p className="m-0 text-[0.8125rem] text-muted">{t('typing-restore-why', { machine: name })}</p>
      <ul className="m-0 grid gap-1 ps-4 text-[0.8125rem] text-ink" data-typing-restore-rows>
        {rows.map((g) => <li key={`${g.scope} ${g.commands.join(',')} ${g.expiresAtMs}`}>{row(g)}</li>)}
      </ul>
      {failed && <p role="alert" className="m-0 text-[0.8125rem] text-danger">{t(failed)}</p>}
      <div className="dialog-actions flex flex-wrap justify-end gap-2">
        <Button disabled={busy} onClick={onLater}>{t('typing-bar-later')}</Button>
        <AnswerButton variant="primary" disabled={busy} onClick={() => void allow()}>{busy ? t('grant-allowing') : t('typing-restore-allow')}</AnswerButton>
      </div>
    </section>
  );
}
