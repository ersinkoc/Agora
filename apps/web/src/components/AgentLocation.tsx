import type { ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { folderNameOf } from '../net/fleet';
import { visible } from '../net/hidden';
import { machineColourVar, type MachineColour } from '../net/machineColour';
import { Icon } from './Icon';
import { ProjectFolder } from './ProjectMark';

// The logo already identifies the tool. A generated name can shed its prefix as a whole,
// while a person's own name (even one containing a middle dot) clips at its end.
export function AgentHeadingName({ agent }: { agent: AgentTileModel }) {
  const name = visible(agent.name);
  const at = agent.autoName ? -1 : name.lastIndexOf(' · ');
  if (at <= 0) return <>{name}</>;
  return <span className="pane-name truncate">
    <span className="pane-name__front whitespace-pre">{name.slice(0, at + 3)}</span>
    <span className="pane-name__last" data-agent-name-last="">{name.slice(at + 3)}</span>
  </span>;
}

/** In project-first mode the project is already the heading. The agent occupies its place here. */
export function AgentLocation({ agent, colour, frame, agentName }: {
  agent: AgentTileModel; colour?: MachineColour; frame?: MachineColour; agentName?: ReactNode;
}) {
  const full = visible(agent.project || agent.workspace);
  const project = visible(folderNameOf(agent)) || full;
  const machine = visible(agent.machine);
  const branch = agent.branch && visible(agent.branch);
  const title = [agentName ? visible(agent.name) : full, machine, branch].filter(Boolean).join(' · ');
  return <span className="agent-location" data-pane-who-where="" title={title}>
    {agentName ? <span className="agent-location__name">{agentName}</span> : project &&
      <span><ProjectFolder colour={colour} />
        {full !== project && <span className="sr-only">{full}</span>}
        <bdi data-pane-who-folder="" className="truncate" aria-hidden={full !== project || undefined}>{project}</bdi>
      </span>}
    {machine && <span className="pane-head__machine" data-pane-who-machine="">
      {frame && <span className="pane-head__machine-mark" data-machine-colour={frame}
        title={t('pane-machine-colour', { machine })} style={{ background: machineColourVar(frame) }} />}
      <bdi className="truncate">{machine}</bdi>
    </span>}
    {branch && <span data-pane-who-branch=""><Icon name="branch" className="size-3 flex-none" />
      <span dir="rtl" className="truncate"><bdi dir="ltr">{branch}</bdi></span>
    </span>}
  </span>;
}
