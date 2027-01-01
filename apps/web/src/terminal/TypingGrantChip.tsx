import { useContext, useEffect, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { mayBeDone } from '../net/errorText';
import { grantFailureKey } from '../net/useGrantFlow';
import { signedAs } from './signedHere';
import { EXTEND_BEFORE_MS, extendable, grantsChanged, machineReturned, minutesLeft, onGrantsChanged, sameProject, typingGrantFor, wideTypingGrants,
  type ListedGrant, type TypingGrant } from './typingGrant';
import { visible } from '../net/hidden';
import { readTypingChoice } from './typingChoice';
import { TypingGrantsContext, TypingOkContext } from './typingOk';

// t-3728 (ADR-0041 Amendment B, C): the live grant that lets this window type into an agent, "You can type · 52 min", with End. A grant
// wider than one agent says so ("· all of shop-api", "· all on laptop"): End there ends it for every agent in its reach. The minutes
// count down here; the machine's list is read again only when something changed (typingGrant.ts), the window linked to its hub again,
// or the machine came back (App.tsx).
// t-4403 (the maintainer): where it shows. A grant for one agent is a slim line at the bottom of that agent's pane, under the terminal
// where the person types (`TypingGrantChip` with `agentOnly`); a grant for a whole project or machine is shown once, in the window's
// status bar (`TypingGrantsStatus`), never repeated in every pane it covers; nothing about typing is in the pane's head. The full-size
// view, one agent and no status bar, shows whichever grant covers its agent at its bottom.
// In the last minutes (`EXTEND_BEFORE_MS`) the owner's chip offers Extend, one press while typing goes on (ADR-0041 Amendment B, C:
// ask ahead, not on refusal): it signs the same grant again (same reach, same typing commands) for this device's last chosen length,
// then ends the old one, so End on the chip still ends typing there. Only a grant of typing alone is extended (`extendable`), and
// only one this person's own devices signed (t-3777).

/** One live grant, its minutes counting down, with End and, in its last minutes, Extend. Keyed by the grant: a new grant starts anew. */
function TypingGrantShown({ machine, grant, project, machineName }: { machine: string; grant: TypingGrant; project?: string; machineName?: string }) {
  const grants = useContext(TypingGrantsContext);
  const give = useContext(TypingOkContext);
  const [now, setNow] = useState(() => Date.now());
  const [ending, setEnding] = useState(false);
  const [failed, setFailed] = useState<string | undefined>();
  // One End or Extend at a time, at once: two presses in one tick (before `ending` disables the buttons) must not sign two grants.
  const inFlight = useRef(false);
  // The minutes tick at each minute's turn (Extend shows at one of them); the chip goes when the grant ends.
  useEffect(() => {
    const left = grant.expiresAtMs - now;
    if (left <= 0) return;
    const next = left % 60_000 || 60_000;
    const timer = setTimeout(() => setNow(Date.now()), next + 5);
    return () => clearTimeout(timer);
  }, [grant, now]);
  if (grant.expiresAtMs <= now) return null;
  const end = grants?.end;
  const minutes = minutesLeft(grant.expiresAtMs, now);
  const left = t('typing-grant-left', { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
  const text = t('typing-grant', { left, reach: grant.reach, project: project ?? '', machine: machineName ?? '' });
  const endingSoon = grant.expiresAtMs - now <= EXTEND_BEFORE_MS;
  // The length is read at each render, so it is the one the press signs (the bar may have saved a new choice meanwhile).
  const length = readTypingChoice().minutes;
  // t-3777: only a grant this person's own devices signed: re-signing one a member signed (the owner's window lists those too) would
  // make it the owner's, and the member could no longer end it. Such a grant shows End and runs out; the bar asks again then.
  // t-5452: and only one this device signed itself, exactly as listed (terminal/signedHere.ts): a grant the hub lists under one of the
  // person's device ids is not signed again with one press unless this device wrote it down when it signed it. Extend signs the commands
  // this device signed, not the listed ones (the machine spells the typing class out; agent-205's F1).
  const signed = !!give && endingSoon && extendable(grant) && !!grants?.mine?.has(grant.signer)
    ? signedAs({ machine, signer: grant.signer, scope: grant.scope, commands: grant.commands, expiresAtMs: grant.expiresAtMs }) : undefined;
  const offerExtend = !!signed;
  const stop = async () => {
    if (!end || inFlight.current) return;
    inFlight.current = true;
    setEnding(true);
    setFailed(undefined);
    try {
      await end(machine, grant.id);
      grantsChanged(machine);
    } catch (e) {
      // It may have ended: the machine's list is read again, and the chip goes if it did.
      if (mayBeDone(e)) grantsChanged(machine);
      setFailed(mayBeDone(e) ? 'typing-grant-end-uncertain' : 'typing-grant-end-failed');
    } finally {
      inFlight.current = false;
      setEnding(false);
    }
  };
  const extend = async () => {
    if (!give || !signed || inFlight.current) return;
    inFlight.current = true;
    const old = grant;
    setEnding(true);
    setFailed(undefined);
    try {
      await give(machine, { scope: old.scope, commands: signed, kind: 'typing', ttlMs: length * 60_000 });
      // The new grant holds; the old one is ended so the chip's End ends typing there (a failure leaves it to run out, minutes away).
      if (end) await end(machine, old.id).catch(() => undefined);
      grantsChanged(machine);
    } catch (e) {
      setFailed(grantFailureKey(e));
    } finally {
      inFlight.current = false;
      setEnding(false);
    }
  };
  return (
    <span className={endingSoon ? 'typing-grant typing-grant--ending' : 'typing-grant'} data-typing-grant data-grant-reach={grant.reach}>
      <Icon name="keyboard" />
      <span className="truncate">{text}</span>
      {failed && <span role="alert" className="typing-grant__failed">{t(failed)}</span>}
      {/* A press keeps the keyboard where it is (the terminal, typing on): Extend never takes it. */}
      {offerExtend && <button type="button" className="typing-grant__end" disabled={ending} onMouseDown={(e) => e.preventDefault()} onClick={() => void extend()}
        aria-label={t('typing-grant-extend-label', { what: text, length: t('typing-ok-length', { minutes: length }) })}>
        {t('typing-grant-extend', { length: t('typing-ok-length-short', { minutes: length }) })}</button>}
      {end && <button type="button" className="typing-grant__end" disabled={ending} onClick={() => void stop()}
        aria-label={t('typing-grant-end-label', { what: text })}>{t('typing-grant-end')}</button>}
    </span>
  );
}

/** A machine's grant list, read now and again whenever it changes; only the latest read counts (reads can answer out of order: a slow
 *  one before a change, a fast one after it). Undefined until the first answer, and after a failed read the last answer stays: the
 *  next change reads again. */
function useMachineGrants(machine: string | undefined): readonly ListedGrant[] | undefined {
  const grants = useContext(TypingGrantsContext);
  const [list, setList] = useState<readonly ListedGrant[] | undefined>();
  const reads = useRef(0);
  useEffect(() => {
    setList(undefined);
    if (!grants || !machine) return;
    let live = true;
    const read = () => {
      const n = ++reads.current;
      // A copy each time: a read may answer with the very list it gave before, changed in place, and it must still redraw.
      grants.list(machine).then((g) => { if (live && n === reads.current) setList([...g]); }, () => { /* no grant shown is the safe side */ });
    };
    read();
    const off = onGrantsChanged(machine, read);
    return () => { live = false; off(); };
  }, [grants, machine]);
  return list;
}

/** The grant that lets this window type into `agent` (t-3728), drawn where its pane puts it. `agentOnly` (an agent's pane, t-4403): a
 *  grant for this agent alone; one for its whole project or machine is the status bar's (`TypingGrantsStatus`). */
export function TypingGrantChip({ machine, agent, projectId, project, machineName, agentOnly = false }: {
  /** The agent's machine (its id), the agent's own id there, and where it runs, for the words. */
  machine?: string; agent: string; projectId?: string; project?: string; machineName?: string; agentOnly?: boolean;
}) {
  const grants = useContext(TypingGrantsContext);
  const list = useMachineGrants(machine);
  if (!list || !machine) return null;
  const scope = `agent:${agent}`;
  const grant = typingGrantFor(agentOnly ? list.filter((g) => g.scope === scope) : list, scope, projectId, Date.now(), grants?.mine);
  return grant ? <TypingGrantShown key={grant.id} machine={machine} grant={grant} project={project} machineName={machineName} /> : null;
}

/** The grants of one machine that reach a whole project or the machine, one chip each. */
function MachineWideGrants({ machine, machineName, projectName }: { machine: string; machineName: string; projectName: (id: string) => string | undefined }) {
  const list = useMachineGrants(machine);
  if (!list) return null;
  return <>{wideTypingGrants(list, Date.now()).map((g) => <TypingGrantShown key={g.id} machine={machine} grant={g}
    project={g.projectId ? projectName(g.projectId) ?? visible(g.projectId) : undefined} machineName={machineName} />)}</>;
}

/** t-4403: the status bar's typing grants, each grant that reaches a whole project or machine shown once, on the online machines this
 *  window sees. `projects` names a grant's project as the window knows it (the agents' projects); an unknown one shows its id. */
export function TypingGrantsStatus({ machines, projects }: {
  machines: readonly { id: string; name: string; online: boolean }[];
  projects: readonly { projectId?: string; project?: string }[];
}) {
  const grants = useContext(TypingGrantsContext);
  if (!grants) return null;
  const projectName = (id: string) => {
    const p = projects.find((x) => x.projectId && sameProject(x.projectId, id));
    const name = p?.project || p?.projectId;
    return name ? visible(name) : undefined;
  };
  return <>{machines.filter((m) => m.online).map((m) => <MachineWideGrants key={m.id} machine={m.id} machineName={m.name} projectName={projectName} />)}</>;
}

/** The window's link and its online machines (one id a line), for App: a grant may have ended while the window was away from its hub
 *  (it ran out, or was ended from another window) or while a machine was away (a restart ends every grant, ADR-0041), so the chips
 *  read again when the link is back after having been live and when a machine comes back online; never at the first link or the
 *  first view, which every chip reads anyway. A return also compares the machine's grants with the list before it (t-3818: a restart
 *  ends them all, and the restore card offers them again). */
export function useGrantRereads(link: string, online: string): void {
  const was = useRef<{ link: string; live: boolean; online?: Set<string> }>({ link, live: false });
  useEffect(() => {
    const w = was.current;
    if (link === 'live' && w.link !== 'live' && w.live) machineReturned();
    if (link === 'live') w.live = true;
    w.link = link;
  }, [link]);
  useEffect(() => {
    const w = was.current;
    const now = new Set(online ? online.split('\n') : []);
    if (w.online) for (const m of now) if (!w.online.has(m)) machineReturned(m);
    // The first view's machines are the start, not a return.
    if (w.online || now.size > 0) w.online = now;
  }, [online]);
}

/** The chip for a pane that shows `a`: only for a live agent with a terminal, on a machine this window can reach. */
export function typingGrantChipFor(a: { id: string; machineId?: string; projectId?: string; project?: string; machine?: string; terminal?: boolean; closed?: boolean }) {
  if (a.terminal === false || a.closed || !a.machineId) return undefined;
  const project = a.project || a.projectId;
  return { machine: a.machineId, agent: a.id.slice(a.id.indexOf('/') + 1), projectId: a.projectId, project: project ? visible(project) : undefined,
    machineName: a.machine ? visible(a.machine) : undefined };
}
