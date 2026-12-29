import type { CSSProperties } from 'react';
import { replaceHidden } from '../../net/hidden';
import { kindIcon } from '../../net/kindIcons';
import { t } from '../../i18n';
import type { AgentRoleV } from '../../net/team';
import { Icon } from '../Icon';
import { characterById, useAgentLook, useCharacterLookup } from '../../themes/agentLook';
import { useAgentChoice } from '../../net/agentLooks';
import type { AgentChoice } from '../../characters/choiceIds';

// Who an agent is: its assigned colour (`accent`, a `var(--agent-*)` value from the model) as a soft square with a ring, and the first letter
// of its kind. It carries identity wherever the agent appears, instead of a coloured edge. Decorative beside the agent's name; give
// `label` (the agent's name) when the avatar stands alone. `needsYou` adds the amber dot. The kind's mark (`kindIcon`, or `icon`: a URL of a
// one-colour drawing built into the window, never one from a machine) replaces the letter: it is used as a mask over the text colour, so it
// follows the theme and is never rendered as markup. A kind the window has no mark for keeps its letter. Given `role` (from
// `useAgentRoles`: the caller has it, so the kit does not pull the team's code into the sign-in screen), a team's leader wears the
// accent crown on the avatar's corner at the middle and large sizes (t-11062; the small one is too busy with the needs-you dot, the
// row's Leader chip carries it there), and a standing-alone avatar's name says "Leader" at every size.
export function AgentAvatar({ accent, kind, agentId, choice, size = 'm', needsYou, label, icon, role, working }: { accent: string; kind: string; agentId?: string; choice?: AgentChoice | ''; size?: 's' | 'm' | 'l'; needsYou?: boolean; label?: string; icon?: string; role?: AgentRoleV; working?: boolean }) {
  const lead = role?.role === 'leader';
  const saved = useAgentChoice(agentId);
  const selected = choice ?? saved;
  const general = useAgentLook();
  const look = selected ? selected.startsWith('emoji:') ? 'emoji' : 'character' : general;
  const lookup = useCharacterLookup(!!selected);
  const character = look !== 'logo' && lookup
    ? !selected || selected === 'character:kind' ? lookup(kind) : characterById(selected.slice(selected.indexOf(':') + 1))
    : undefined;
  const mark = icon ?? kindIcon(kind);
  const letter = Array.from(replaceHidden(kind, '').trim())[0]?.toLocaleUpperCase() ?? '?';
  const a11y = label ? { role: 'img', 'aria-label': lead ? `${label}, ${t('team-role-leader')}` : label } : { 'aria-hidden': true };
  const body = character && look === 'emoji'
    ? <span className="kit-avatar__emoji" data-agent-look="emoji">{character.emoji}</span>
    : character && look === 'character'
      ? <span className="kit-avatar__icon" data-agent-look="character" style={{ '--icon': `url(${JSON.stringify(character.svg)})` } as CSSProperties} />
      : mark
        ? <span className="kit-avatar__icon" style={{ '--icon': `url(${JSON.stringify(mark)})` } as CSSProperties} />
        : letter;
  const motion = working && character && look === 'character' ? ' kit-avatar--working' : '';
  return (
    <span className={`kit-avatar${size === 'm' ? '' : ` kit-avatar--${size}`}${motion}`} style={{ '--avatar': accent } as CSSProperties} {...a11y}>
      {body}
      {lead && size !== 's' ? <span className={`kit-avatar__lead${role?.away ? ' kit-avatar__lead--away' : ''}`} data-leader-crown=""><Icon name="crown" className="size-full" /></span> : null}
      {needsYou ? <span className="kit-avatar__dot" /> : null}
    </span>
  );
}
