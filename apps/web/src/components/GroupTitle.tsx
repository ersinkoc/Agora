import type { CSSProperties, ReactNode } from 'react';
import type { GroupBy } from '../net/fleet';
import type { TitleLook } from '../net/groupTitles';
import type { UiState } from '../model';
import { Icon } from './Icon';
import { AgentAvatar, StatusMark } from './kit';
import './groupTitle.css';

/** What a group's section carries for its look: nothing for the head as always. `colour` is a CSS colour; a group without one is grey. */
export const titleProps = (look: TitleLook, colour?: string) => look === 'classic' ? {}
  : { 'data-title-look': look, style: { '--group-colour': colour ?? 'var(--text-muted)' } as CSSProperties };

/** The mark of a group drawn as a card: a machine, a folder, the kind's own mark or the state's. `children` is a machine's online dot. */
export function TitleMark({ by, groupKey, children }: { by: GroupBy; groupKey: string; children?: ReactNode }) {
  return <span className="group-title__mark" data-title-mark={by}>
    {by === 'kind' ? <AgentAvatar accent="var(--group-colour)" kind={groupKey} size="s" />
      : by === 'state' ? <span aria-hidden className="contents"><StatusMark state={groupKey as UiState} failed={groupKey === 'failed'} /></span>
        : <Icon name={by === 'machine' ? 'machine' : 'folder'} className="size-4" />}
    {children}
  </span>;
}
