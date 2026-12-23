import * as Dialog from '@radix-ui/react-dialog';
import { useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
import { visible } from '../net/hidden';
import { foldProjectId } from '../terminal/typingGrant';
import { permissionState } from '../net/teamGrant';
import { TEAM_ROLES, rolesByAgent, type TeamRoleName, teamBoard, teamKey, teamRows } from '../net/team';
import { teamCandidates, teamRefused, teamRequest, type TeamError } from '../net/teamActions';
import { TeamRefusalNote } from './TeamRefusalNote';
import { LeaderActionContext } from './CloseAgent';
import { TeamContext, type TeamSource } from './ProjectTeam';
import { Button } from './kit';

// A project can have both a shared and a local board. Never pick between distinct writers for the person.
export function leaderChoices(source: TeamSource | undefined, boards: readonly BoardModel[]) {
  const choices = new Map<string, Choice | undefined>();
  // F518996: nothing to change while the link is away.
  if (!source?.send || source.away) return choices;
  const groups = new Map<string, AgentTileModel[]>();
  for (const agent of source.agents) {
    if (!agent.projectId || agent.closed) continue;
    const key = foldProjectId(agent.projectId);
    const group = groups.get(key);
    if (group) group.push(agent);
    else groups.set(key, [agent]);
  }
  const seen = new Set<string>();
  for (const board of boards) {
    const target = teamBoard(board);
    if (!target || !source.speaks(board)) continue;
    const agents = groups.get(foldProjectId(target.projectId));
    if (!agents) continue;
    const key = teamKey(target.projectId, target.writer?.id);
    if (seen.has(key)) continue;
    seen.add(key);
    const team = source.teams?.get(key);
    if (team?.stale) continue;
    const leader = team?.members.find(m => m.role === 'leader');
    const current = team && leader && teamRows({ ...team, members: [leader] }, agents, source.online)[0];
    const assigned = rolesByAgent(team, agents);
    for (const c of teamCandidates(agents, target, source.online)) {
      const id = c.agent.id;
      const remove = current?.agent?.id === id && current.member.identity.firstRun === c.identity.firstRun;
      const label = remove ? 'team-remove-leader' : current ? 'team-change-leader' : 'team-make-leader';
      choices.set(id, choices.has(id) ? undefined : {
        key: () => JSON.stringify([key, team?.version, c.identity, c.run]),
        label, name: c.agent.name, old: current && (current.agent?.name ?? current.member.identity.agent),
        endsPermission: () => permissionState(team?.grant, current?.member, Date.now()) === 'in-force',
        assigned: assigned.get(id),
        request: (role) => teamRequest(target, team, role === 'clear' || remove ? { kind: 'clear', identity: c.identity }
          : { kind: 'role', role: role ?? 'leader', identity: c.identity, run: c.run }),
      });
    }
  }
  return choices;
}

type RoleChange = Exclude<TeamRoleName, 'leader'> | 'clear';
interface Choice {
  assigned?: TeamRoleName;
  key: () => string; label: string; name: string; old?: string; endsPermission: () => boolean;
  request: (role?: RoleChange) => ReturnType<typeof teamRequest>;
}

export function LeaderMenu({ boards, children }: { boards: readonly BoardModel[]; children: ReactNode }) {
  const source = useContext(TeamContext);
  const choices = useMemo(() => leaderChoices(source, boards), [source, boards]);
  const [ask, setAsk] = useState<{ id: string; key: string; endsPermission: boolean; role?: RoleChange }>();
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const [error, setError] = useState<TeamError>();
  const item = useMemo(() => (agent: AgentTileModel) => {
    const choice = choices.get(agent.id);
    if (!choice) return;
    const askFor = (role?: RoleChange) => {
      setError(undefined);
      setAsk({ id: agent.id, key: choice.key(), endsPermission: !role && choice.endsPermission(), role });
    };
    const roles = choice.label === 'team-remove-leader' || choice.assigned === 'leader' ? undefined : {
      label: t('team-give-role'), icon: 'agents' as const,
      items: [
        ...TEAM_ROLES.flatMap(role => role === 'leader' ? [] : [{
          label: t(`team-role-${role}`), checked: role === choice.assigned, run: () => askFor(role),
        }]),
        ...(choice.assigned ? [{ label: t('team-remove-role'), divider: true, run: () => askFor('clear') }] : []),
      ],
    };
    return { label: t(choice.label), run: () => askFor(), roles };
  }, [choices]);
  const choice = ask && choices.get(ask.id);
  const action = ask?.role === 'clear' ? t('team-remove-role') : ask?.role
    ? t('team-make-role', { role: t(`team-role-${ask.role}`) }) : choice && t(choice.label);
  const openKey = choice && ask && choice.key() === ask.key ? ask.key : undefined;
  useEffect(() => {
    genRef.current += 1;
    busyRef.current = false;
    setBusy(false);
    setError(undefined);
    return () => { genRef.current += 1; busyRef.current = false; };
  }, [openKey]);
  const confirm = async () => {
    if (!source?.send || source.away || !choice || choice.key() !== ask?.key || busyRef.current) return;
    busyRef.current = true;
    const gen = genRef.current;
    setBusy(true);
    try {
      await source.send(choice.request(ask.role));
      if (genRef.current === gen) setAsk(undefined);
    } catch (e) {
      if (genRef.current === gen) setError(teamRefused(e));
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  return <LeaderActionContext.Provider value={item}>
    {children}
    {choice && ask && choice.key() === ask.key && <Dialog.Root open onOpenChange={open => { if (!open && !busy) setAsk(undefined); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content className="kit-dialog z-[60]" aria-describedby={undefined}>
          <div className="col-span-2 grid min-w-0 gap-3">
            <Dialog.Title className="kit-dialog__title">{action}</Dialog.Title>
            <p className="m-0 text-sm">{ask.role ? t('team-member-actions', { agent: visible(choice.name) }) : t(choice.label === 'team-remove-leader' ? 'team-confirm-remove-leader'
              : choice.old ? 'team-leader-confirm-change' : 'team-leader-confirm', { agent: visible(choice.name), old: visible(choice.old ?? '') })}</p>
            {ask.endsPermission && <p className="m-0 text-xs text-muted">{t('team-permission-ends-on-change')}</p>}
            {error && <TeamRefusalNote error={error} className="m-0 text-danger" />}
            <div className="flex flex-wrap justify-end gap-2">
              <Button disabled={busy} onClick={() => setAsk(undefined)}>{t('team-cancel')}</Button>
              <Button variant="primary" disabled={busy} onClick={() => void confirm()}>{action}</Button>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>}
  </LeaderActionContext.Provider>;
}
