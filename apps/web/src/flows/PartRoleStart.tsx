// t-6005 (agent-224's plan b): Set up a flow's way on for a part whose role nobody runs. Start opens the Team tab's start of that role's
// agent over Set up (`RoleStart`), which keeps its choices; the part then follows the start as the Team tab's started rows do, and once the
// agent is here the person gives it the role with one click. Offered only where the Team tab offers it: the owner's window holds the team,
// this window can start agents, and a connected machine has a folder of the project.
import { useContext, useState } from 'react';
import { GiveContext } from '../components/GiveTask';
import { Icon } from '../components/Icon';
import { Button, Pill } from '../components/kit';
import { TeamContext } from '../components/ProjectTeam';
import { RoleStart, roleStartChoices } from '../components/roleStart';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { teamKey, teamRows, type TeamRoleName } from '../net/team';
import { teamRefusal, teamRequest } from '../net/teamActions';
import { forgetRoleStart, roleStartRows, useRoleStarts } from '../net/teamStart';
import { flowKeyParts } from './flowSource';

export function PartRoleStart({ flowKey, role, demo }: { flowKey: string; role: TeamRoleName; /** The demo window's own start. */ demo?: () => void }) {
  const teams = useContext(TeamContext);
  const starter = useContext(GiveContext)?.start;
  useRoleStarts();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  if (demo) return <Button size="sm" data-flow-part-start="" onClick={demo}>{t('flow-part-start')}</Button>;
  const { projectId, writer } = flowKeyParts(flowKey);
  const target = writer ? { projectId, writer: { id: writer } } : { projectId };
  const team = teams?.teams?.get(teamKey(projectId, writer));
  // A stale team's members are not known here: as on the Team tab, nothing is offered until the window has the whole team again.
  const send = teams?.send && !team?.stale ? teams.send : undefined;
  if (!teams || !send) return null;
  const held = new Set(teamRows(team, teams.agents, teams.online).map((r) => JSON.stringify(r.member.identity)));
  const row = roleStartRows(target, teams.agents, teams.online, held).find((r) => r.start.role === role);
  if (row) {
    const give = async () => {
      const c = row.candidate;
      if (!c) return;
      setBusy(true);
      setError(undefined);
      try {
        await send(teamRequest(target, team, { kind: 'role', role, identity: c.identity, run: c.run }));
        forgetRoleStart(row.start.agentKey);
      } catch (e) {
        setError(teamRefusal(e));
      } finally {
        setBusy(false);
      }
    };
    return <span className="flow-part__start" data-flow-part-started={row.state}>
      <span className="truncate">{row.agent ? visible(row.agent.name) : t('team-start-new', { role: t(`team-role-${role}`) })}</span>
      {row.state === 'ready'
        ? <Button size="sm" variant="primary" disabled={busy} data-flow-part-give="" onClick={() => { void give(); }}>{t(role === 'leader' ? 'team-make-leader' : 'team-start-give')}</Button>
        : <Pill>{t(row.state === 'starting' ? 'team-start-starting' : 'team-start-waiting')}</Pill>}
      <button type="button" className="ide-iconbtn pointer-coarse:size-11" disabled={busy} aria-label={t('team-start-forget')} title={t('team-start-forget')}
        onClick={() => forgetRoleStart(row.start.agentKey)}><Icon name="close" /></button>
      {error && <span role="alert" className="basis-full text-caption text-danger">{t(error)}</span>}
    </span>;
  }
  const choices = roleStartChoices(starter, target);
  if (!starter || !choices) return null;
  return <>
    <Button size="sm" data-flow-part-start="" onClick={() => setOpen(true)}>{t('flow-part-start')}</Button>
    {open && <RoleStart starter={starter} choices={choices} target={target} projectId={projectId} role={role} overSetup onClose={() => setOpen(false)} />}
  </>;
}
