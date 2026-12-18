import { withBrief } from './RoleBrief';
// t-2126, shared since t-6005: starting an agent for a team role, from its preset, where this window can start agents and a connected
// machine has a folder of the project. The Team tab opens it, and so does Set up a flow for a part whose role nobody runs. The start is
// noted for the board (`noteRoleStart`), and the person gives the role once the agent runs (the Team tab's started rows, Set up's part).
import type { TeamRoleName } from '../net/team';
import { noteRoleStart, rolePreset, teamStartChoices } from '../net/teamStart';
import { SIGN_IN_CARD } from '../net/signIn';
import { readyStarted } from '../readyAgent/instruction';
import type { StartForTask } from './GiveTask';
import { StartAgent } from './StartAgent';
import { sameProject } from '../terminal/typingGrant';

type Board = { projectId: string; writer?: { id: string } };

/** Where a role's agent may start for this board's team: its project's folders on connected machines (the writer's alone for a machine's
 *  own board). Undefined when there is none, or no role preset to start from. */
export function roleStartChoices(starter: StartForTask | undefined, target: Board) {
  if (!starter || !rolePreset('developer')) return undefined;
  const choices = teamStartChoices(starter.projects, starter.machines, target);
  return choices.projects.length > 0 ? choices : undefined;
}

/** The start of one role's agent, from the role's preset. `projectId`: the project this copy of the board shows; an agent started in
 *  another project's folder could never take the role. */
export function RoleStart({ starter, choices, target, projectId, role, brief = '', initialNode, initialKind, overSetup, onClose }: {
  starter: StartForTask; choices: NonNullable<ReturnType<typeof roleStartChoices>>; target: Board; projectId: string; role: TeamRoleName; brief?: string;
  initialNode?: string; initialKind?: string;
  /** Opened from Set up a flow, over it: the role is given there, and Set up is dimmed under the start. */
  overSetup?: boolean;
  onClose: () => void;
}) {
  const preset = withBrief(role, brief);
  if (!preset) return null;
  return <StartAgent projects={choices.projects} machines={choices.machines}
    initialNode={initialNode} initialKind={initialKind}
    trust={starter.trust} askApproval={starter.askApproval} loadKinds={starter.loadKinds} loadAccounts={starter.loadAccounts} inspect={starter.inspect} list={starter.list}
    ready={preset}
    {...(overSetup ? { readyIntro: 'flow-start-intro', stacked: true } : {})}
    onStart={async (node, info, kind, separate, acceptIdentityChange, launch, first) => {
      if (!sameProject(info.projectId, projectId)) return 'team-start-other-project';
      const r = await starter.launch(node, info, kind, separate, acceptIdentityChange, launch);
      // t-606: the agent waits to be signed in from its card, which this window would cover: it closes.
      if ('failure' in r && r.failure === SIGN_IN_CARD) { onClose(); return undefined; }
      if ('failure' in r) return r.failure;
      if (r.agentId) {
        readyStarted(`${node}/${r.agentId}`, preset, first);
        noteRoleStart(`${node}/${r.agentId}`, target, role);
      }
      onClose();
      return undefined;
    }}
    onClose={onClose} />;
}
