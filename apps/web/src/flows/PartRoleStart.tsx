import { actsFreely } from '../components/sessionChoice';
import { RoleBrief } from '../components/RoleBrief';
// t-6005 (agent-224's plan b): Set up a flow's way on for a part whose role nobody runs. Start opens the Team tab's start of that role's
// agent over Set up (`RoleStart`), which keeps its choices; the part then follows the start as the Team tab's started rows do, and once the
// agent is here the person gives it the role with one click. Offered only where the Team tab offers it: the owner's window holds the team,
// this window can start agents, and a connected machine has a folder of the project.
import { useContext, useState, useEffect, useRef } from 'react';
import { GiveContext } from '../components/GiveTask';
import { Icon } from '../components/Icon';
import { Button, Pill } from '../components/kit';
import { TeamContext } from '../components/teamSource';
import { RoleStart, roleStartChoices } from '../components/roleStart';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { runsAgain, teamKey, teamRows, type TeamRoleName } from '../net/team';
import { candidateOf, teamCandidates, teamRefused, teamRequest, type TeamError } from '../net/teamActions';
import { TeamRefusalNote } from '../components/TeamRefusalNote';
import { forgetRoleStart, roleStartRows, useRoleStarts } from '../net/teamStart';
import type { FlowBinding } from './flow';
import { flowKeyParts } from './flowSource';

export function PartRoleStart({ flowKey, role, demo }: { flowKey: string; role: TeamRoleName; /** The demo window's own start. */ demo?: () => void }) {
  const teams = useContext(TeamContext);
  const starter = useContext(GiveContext)?.start;
  useRoleStarts();
  const [draft, setDraft] = useState<{ role: TeamRoleName; flowKey: string; value: string }>();
  const brief = draft?.role === role && draft.flowKey === flowKey ? draft.value : '';
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<TeamError>();
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const { projectId, writer } = flowKeyParts(flowKey);
  const target = writer ? { projectId, writer: { id: writer } } : { projectId };
  const team = teams?.teams?.get(teamKey(projectId, writer));
  // A stale team's members are not known here: as on the Team tab, nothing is offered until the window has the whole team again.
  const send = teams?.send && !teams.away && !team?.stale ? teams.send : undefined;
  const canSend = !demo && !!send;
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setError(undefined);
    return () => { genRef.current++; busyRef.current = false; };
  }, [flowKey, role, canSend]);
  if (demo) return <Button size="sm" data-flow-part-start="" onClick={demo}>{t('flow-part-start')}</Button>;
  if (!teams || !send) return null;
  const held = new Set(teamRows(team, teams.agents, teams.online).map((r) => JSON.stringify(r.member.identity)));
  const row = roleStartRows(target, teams.agents, teams.online, held).find((r) => r.start.role === role);
  if (row) {
    const give = async () => {
      const c = row.candidate;
      if (!c || busyRef.current) return;
      busyRef.current = true;
      const gen = ++genRef.current;
      setBusy(true);
      setError(undefined);
      try {
        await send(teamRequest(target, team, { kind: 'role', role, identity: c.identity, run: c.run }));
        if (genRef.current === gen) forgetRoleStart(row.start.agentKey);
      } catch (e) {
        if (genRef.current === gen) setError(teamRefused(e));
      } finally {
        if (genRef.current === gen) {
          busyRef.current = false;
          setBusy(false);
        }
      }
    };
    return <span className="flow-part__start" data-flow-part-started={row.state}>
      <span className="truncate">{row.agent ? visible(row.agent.name) : t('team-start-new', { role: t(`team-role-${role}`) })}</span>
      {row.state === 'ready'
        ? <Button size="sm" variant="primary" disabled={busy} data-flow-part-give="" onClick={() => { void give(); }}>{t(role === 'leader' ? 'team-make-leader' : 'team-start-give')}</Button>
        : <Pill>{t(row.state === 'starting' ? 'team-start-starting' : 'team-start-waiting')}</Pill>}
      <button type="button" className="ide-iconbtn pointer-coarse:size-11" disabled={busy} aria-label={t('team-start-forget')} title={t('team-start-forget')}
        onClick={() => forgetRoleStart(row.start.agentKey)}><Icon name="close" /></button>
      {error && <TeamRefusalNote error={error} className="m-0 basis-full text-caption text-danger" box="basis-full" />}
    </span>;
  }
  const choices = roleStartChoices(starter, target);
  if (!starter || !choices) return null;
  return <>
    <details className="min-w-0 basis-full text-xs">
      <summary className="cursor-pointer text-accent">{t('brief-title')}</summary>
      <RoleBrief source={teams.specialists ? { project: projectId, node: writer, version: team?.version ?? '0', send } : undefined}
        role={role} value={brief} change={value => setDraft({ role, flowKey, value })} />
    </details>
    <Button size="sm" data-flow-part-start="" onClick={() => setOpen(true)}>{t('flow-part-start')}</Button>
    {open && <RoleStart brief={brief} starter={starter} choices={choices} target={target} projectId={projectId} role={role} overSetup onClose={() => setOpen(false)} />}
  </>;
}

/** A new team member, explicitly chosen for this part. Never pick a replacement after a restart. */
export function RunningRole({ flowKey, role, disabled, assign, fallback, warnSkip }: {
  flowKey: string; role: TeamRoleName; disabled: boolean; fallback: React.ReactNode; warnSkip?: boolean;
  assign: (agent: Extract<FlowBinding, { agent: unknown }>['agent'], give: () => Promise<unknown>) => Promise<void>;
}) {
  const teams = useContext(TeamContext);
  const [picked, setPicked] = useState('');
  const [error, setError] = useState<TeamError>();
  const sending = useRef(false);
  const { projectId, writer } = flowKeyParts(flowKey);
  const team = teams?.teams?.get(teamKey(projectId, writer));
  const send = teams?.send;
  if (!teams || !send || teams.away || team?.stale || (role === 'leader' && team?.members.some(m => m.role === role))) return fallback;
  const target = writer ? { projectId, writer: { id: writer } } : { projectId };
  const held = new Set(teamRows(team, teams.agents, teams.online).map(r => JSON.stringify(r.member.identity)));
  const candidates = teamCandidates(teams.agents, target, teams.online)
    .filter(c => !held.has(JSON.stringify(c.identity)))
    .map(c => ({ ...c, free: c.agent.skipsPermissions || actsFreely(c.agent.session),
      value: JSON.stringify([c.identity, c.run, team?.version]),
      label: t('flow-part-who', { agent: visible(c.agent.name), machine: visible(c.agent.machine) }) }));
  if (!candidates.length) return fallback;
  const selected = candidates.find(c => c.value === picked);
  const give = async () => {
    if (!selected || disabled || sending.current) return;
    sending.current = true;
    setError(undefined);
    try {
      const { identity, run, agent } = selected;
      await assign({ ...identity, name: agent.name }, () => send(teamRequest(target, team, { kind: 'role', role, identity, run })));
    } catch (e) {
      setError(teamRefused(e));
    } finally { sending.current = false; }
  };
  return <span className="flow-part__start">
    <select className="min-h-9 min-w-0 max-w-full flex-1 px-2 text-sm pointer-coarse:min-h-11" data-flow-running=""
      aria-label={t('flow-running-label', { role: t(`team-role-${role}`) })} value={selected?.value ?? ''} disabled={disabled}
      onChange={event => { setPicked(event.target.value); setError(undefined); }}>
      <option value="">{t('flow-running-pick')}</option>
      {candidates.map(c => <option key={c.value} value={c.value}>{c.label} · {visible(c.agent.id)}{c.free && ` · ${t('flow-running-free')}`}</option>)}
    </select>
    {selected && <>
      {selected.free && warnSkip && <span className="basis-full text-caption text-danger">{t('flow-part-refused-skip')}</span>}
      <span className="basis-full text-caption text-muted wrap-anywhere">{t('flow-running-keeps', { agent: selected.label, role: t(`team-role-${role}`) })}</span>
      <Button size="sm" data-flow-running-give="" disabled={disabled} onClick={() => void give()}>{t('team-give-role-confirm')}</Button>
    </>}
    {error && <TeamRefusalNote error={error} className="m-0 basis-full text-caption text-danger" box="basis-full" />}
  </span>;
}

/** t-17060: the part's agent runs, but under a new run its role is not given to (after its machine restarted, say). The Team tab's own way
 *  on, here too: the role goes to that run on the owner's click, never by itself. */
export function PartRunAgain({ flowKey, binding }: { flowKey: string; binding: FlowBinding }) {
  const teams = useContext(TeamContext);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<TeamError>();
  const sending = useRef(false);
  const { projectId, writer } = flowKeyParts(flowKey);
  const team = teams?.teams?.get(teamKey(projectId, writer));
  const send = teams?.send && !teams.away && !team?.stale ? teams.send : undefined;
  if (!teams || !send) return null;
  const row = teamRows(team, teams.agents, teams.online).find((r) => runsAgain(r) && ('role' in binding ? r.member.role === binding.role
    : r.member.identity.node === binding.agent.node && r.member.identity.agent === binding.agent.agent));
  const now = row?.agent && candidateOf(row.agent);
  if (!row || !now) return null;
  const give = async () => {
    if (sending.current) return;
    sending.current = true;
    setBusy(true);
    setError(undefined);
    try {
      await send(teamRequest(writer ? { projectId, writer: { id: writer } } : { projectId }, team, { kind: 'role', role: row.member.role, identity: row.member.identity, run: now.run }));
    } catch (e) { setError(teamRefused(e)); }
    sending.current = false;
    setBusy(false);
  };
  return <>
    <Button size="sm" variant="primary" disabled={busy} data-flow-part-again="" onClick={() => { void give(); }}>{t('team-use-current-run')}</Button>
    {error && <TeamRefusalNote error={error} className="m-0 basis-full text-caption text-danger" box="basis-full" />}
  </>;
}

// Display the current assignment only while the board and version still match.
export function useAssignmentLabels(key: string) {
  const teams = useContext(TeamContext);
  const { projectId, writer } = flowKeyParts(key);
  const team = teams?.teams?.get(teamKey(projectId, writer));
  const send = teams?.specialists && !teams.away && !team?.stale ? teams.send : undefined;
  type Options = ReturnType<typeof import('../components/Specialists').assignmentOptions>;
  const [labels, set] = useState<{ key: string } & Options>();
  const stamp = JSON.stringify([key, team?.version]);
  const enabled = !!send;
  useEffect(() => {
    if (!send || !team) return;
    let active = true;
    void import('../components/Specialists').then(async m => {
      if (!active) return;
      const names = await m.assignmentLabels(send, team);
      if (active) set({ key: stamp, ...m.assignmentOptions(names) });
    }).catch(() => {});
    return () => { active = false; };
  }, [enabled, stamp]);
  return enabled && labels?.key === stamp ? labels : undefined;
}
