import { t } from '../i18n';
import type { ProjectSpread } from '../net/fleet';
import { visible } from '../net/view';
import { Icon } from './Icon';
import { Menu, type MenuItem } from '../layout/Menu';
import { colourItems } from './ColourChoice';
import { machineColourVar, type MachineColour } from '../net/machineColour';
import { chooseProjectColour, hasProjectColour } from '../net/projectColour';

// The same project open on several machines, said once and the same way everywhere (cards, the agent list, group headers): a chip with the
// machine count, the machines' names on hover. Only drawn for a project the hub identified on more than one machine (net/fleet.ts,
// `sharedAcross`); never from folder names.
export function ProjectChip({ spread, compact }: { spread: ProjectSpread; compact?: boolean }) {
  const count = spread.machines.length;
  const full = `${t('fleet-same-project', { count })}. ${t('fleet-same-project-on', { machines: spread.machines.map(visible).join(', ') })}`;
  return (
    <span className="ide-chip w-fit flex-none self-center text-xs" title={full} aria-label={full} role="img">
      <Icon name="folder" className="size-3" />
      <span aria-hidden>{compact ? `×${count}` : t('fleet-same-project', { count })}</span>
    </span>
  );
}

// A gentle hint: agents on more than one machine have changes in the same project right now. It does not say they conflict.
export function ProjectHint({ spread }: { spread: ProjectSpread }) {
  if (spread.changing < 2) return null;
  return <p role="note" className="m-0 flex items-center gap-1.5 text-xs text-muted"><Icon name="warn" className="size-3.5" />{t('fleet-project-changing', { count: spread.changing })}</p>;
}

// ADR-0113 amendment (t-571): a project's colour is on its folder icon, wherever the project is named (the Agents list's folder rows and
// Project headings, an agent's header), and a soft tint of it fills the project-first head card (app.css `.pane-head[data-project-tint]`). The frame
// line stays the machine's, so one mark never means two things. No colour, a plain icon.
export function ProjectFolder({ colour, className = 'size-3.5' }: { colour?: MachineColour; className?: string }) {
  if (!colour) return <Icon name="folder" className={className} />;
  return <span className="inline-flex flex-none" data-project-colour={colour} style={{ color: machineColourVar(colour) }}><Icon name="folder" className={className} /></span>;
}

/** The colours a project can take, the current one ticked: the items of its colour menu (and of the Colour entry of its row's menu). */
export function projectColourItems(projectId: string, name: string, colour: MachineColour): MenuItem[] {
  return colourItems({
    label: t('project-colour', { name: visible(name) }), colour, chosen: hasProjectColour(projectId), choose: (c) => chooseProjectColour(projectId, c),
  });
}

// A project's colour is changed in one place only (ADR-0024): this menu on its heading when the list is grouped by project.
export function ProjectColourMenu({ projectId, name, colour, className }: { projectId: string; name: string; colour: MachineColour; className?: string }) {
  const items = projectColourItems(projectId, name, colour);
  return <Menu label={t('project-colour', { name: visible(name) })} items={items} className={className}><Icon name="palette" className="size-3.5" /></Menu>;
}
