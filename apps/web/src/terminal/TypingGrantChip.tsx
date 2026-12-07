import { useContext, useEffect, useState } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { grantsChanged, minutesLeft, onGrantsChanged, typingGrantFor, type TypingGrant } from './typingGrant';
import { visible } from '../net/hidden';
import { TypingGrantsContext } from './typingOk';

// t-3728 (ADR-0041 Amendment B, C): in an agent's pane header, the live grant that lets this window type into it, "You can type ·
// 52 min", with End. A grant wider than this agent says so ("· all of shop-api", "· all on laptop"): End here ends it for every agent
// in its reach. The minutes count down here; the machine's list is read again only when something changed (typingGrant.ts).
export function TypingGrantChip({ machine, agent, projectId, project, machineName }: {
  /** The agent's machine (its id), the agent's own id there, and where it runs, for the words. */
  machine?: string; agent: string; projectId?: string; project?: string; machineName?: string;
}) {
  const grants = useContext(TypingGrantsContext);
  const [grant, setGrant] = useState<TypingGrant | undefined>();
  const [now, setNow] = useState(() => Date.now());
  const [ending, setEnding] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!grants || !machine) return;
    let live = true;
    const read = () => {
      grants.list(machine).then((g) => {
        if (!live) return;
        const at = Date.now();
        setNow(at);
        setGrant(typingGrantFor(g, `agent:${agent}`, projectId, at));
      }, () => { /* the chip waits for the next change: no grant shown is the safe side */ });
    };
    read();
    const off = onGrantsChanged(machine, read);
    return () => { live = false; off(); };
  }, [grants, machine, agent, projectId]);
  // The minutes tick at each minute's turn; the chip goes when the grant ends.
  useEffect(() => {
    if (!grant) return;
    const left = grant.expiresAtMs - now;
    if (left <= 0) { setGrant(undefined); return; }
    const next = left % 60_000 || 60_000;
    const timer = setTimeout(() => setNow(Date.now()), next + 5);
    return () => clearTimeout(timer);
  }, [grant, now]);
  if (!grant || !machine || grant.expiresAtMs <= now) return null;
  const end = grants?.end;
  const minutes = minutesLeft(grant.expiresAtMs, now);
  const left = t('typing-grant-left', { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
  const text = t('typing-grant', { left, reach: grant.reach, project: project ?? '', machine: machineName ?? '' });
  const stop = async () => {
    if (!end || ending) return;
    setEnding(true);
    setFailed(false);
    try {
      await end(machine, grant.id);
      grantsChanged(machine);
    } catch {
      setFailed(true);
    } finally {
      setEnding(false);
    }
  };
  return (
    <span className="typing-grant" data-typing-grant>
      <Icon name="keyboard" />
      <span className="truncate">{text}</span>
      {failed && <span role="alert" className="typing-grant__failed">{t('typing-grant-end-failed')}</span>}
      {end && <button type="button" className="typing-grant__end" disabled={ending} onClick={() => void stop()}
        aria-label={t('typing-grant-end-label', { what: text })}>{t('typing-grant-end')}</button>}
    </span>
  );
}

/** The chip for a pane that shows `a`: only for a live agent with a terminal, on a machine this window can reach. */
export function typingGrantChipFor(a: { id: string; machineId?: string; projectId?: string; project?: string; machine?: string; terminal?: boolean; closed?: boolean }) {
  if (a.terminal === false || a.closed || !a.machineId) return undefined;
  const project = a.project || a.projectId;
  return { machine: a.machineId, agent: a.id.slice(a.id.indexOf('/') + 1), projectId: a.projectId, project: project ? visible(project) : undefined,
    machineName: a.machine ? visible(a.machine) : undefined };
}
