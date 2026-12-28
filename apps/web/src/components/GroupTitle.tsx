import type { CSSProperties, ReactNode } from 'react';
import type { GroupBy } from '../net/fleet';
import type { TitleLook } from '../net/groupTitles';
import type { UiState } from '../model';
import { machineColourVar, type MachineColour } from '../net/machineColour';
import { customVar, isCustom, solid } from '../themes/custom';
import { Icon } from './Icon';
import { AgentAvatar, StatusMark } from './kit';
import './groupTitle.css';

/** What a group's section carries for its look: only the colour of its mark for the head as always. `colour` is the group's, or a state's
 *  own as a CSS value; a group without one is grey. A custom colour brings what its head needs to stay readable (themes/custom.ts). */
export const titleProps = (look: TitleLook, colour?: MachineColour | `var(${string}`) => look === 'classic' ? { style: headVars(look, colour) as CSSProperties }
  : { 'data-title-look': look, style: headVars(look, colour) as CSSProperties };
function headVars(look: TitleLook, colour?: MachineColour | `var(${string}`): Record<string, string> {
  if (!colour) return { '--group-colour': 'var(--text-muted)' };
  if (!isCustom(colour)) return { '--group-colour': colour.startsWith('var(') ? colour : machineColourVar(colour as MachineColour) };
  if (look === 'solid') {
    const { ink, lift } = solid(colour);
    return { '--group-colour': colour, '--group-ink': ink, '--group-lift': lift, '--group-edge': `inset 0 0 0 1px ${customVar(colour, 'mark')}` };
  }
  return { '--group-colour': customVar(colour, 'mark'), '--group-fill': colour, '--group-soft': customVar(colour, 'soft'), '--group-word': customVar(colour, 'word') };
}

/** The mark of a group drawn as a card: a machine, a folder, the kind's own mark or the state's. `children` is a machine's online dot. */
export function TitleMark({ by, groupKey, children }: { by: GroupBy; groupKey: string; children?: ReactNode }) {
  return <span className="group-title__mark" data-title-mark={by}>
    {by === 'kind' ? <AgentAvatar accent="var(--group-colour)" kind={groupKey} size="s" />
      : by === 'state' ? <span aria-hidden className="contents"><StatusMark state={groupKey as UiState} failed={groupKey === 'failed'} /></span>
        : <Icon name={by === 'machine' ? 'machine' : 'folder'} className="size-4" />}
    {children}
  </span>;
}
