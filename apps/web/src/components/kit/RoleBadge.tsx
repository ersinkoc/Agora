import { Icon, type IconName } from '../Icon';
import { t } from '../../i18n';
import type { TeamRoleName } from '../../net/team';

/** Why a role's agent is not the one at work now: its run is not the one the team bound, or its machine is not connected. */
export type RoleAway = 'not-running' | 'restarted' | 'offline';

/** t-5806: a role in words, as a picker's quiet hint or a name's tooltip says it: "Leader", "Leader not running", "Developer: Offline". */
export function roleWords(role: TeamRoleName | undefined, away?: RoleAway): string | undefined {
  if (!role) return undefined;
  const word = t(`team-role-${role}`);
  if (!away) return word;
  return role === 'leader' ? t(`team-leader-${away}`) : t('team-role-badge-away', { role: word, state: t(`team-state-${away}`) });
}

export const roleIcons: Record<TeamRoleName, IconName> = {
  leader: 'agents', developer: 'code', reviewer: 'check', communications: 'chat', board_keeper: 'board',
};

export function RoleBadge({ role, away, compact, fit, className }: { role?: TeamRoleName; away?: RoleAway; compact?: boolean; fit?: 'row'; className?: string }) {
  if (!role) return null;
  const word = t(`team-role-${role}`);
  const state = away && roleWords(role, away);
  const tone = role === 'leader' ? 'role-badge--leader' : 'role-badge--quiet';
  return (
    <span className={`role-badge gap-1 ${tone}${away ? ' role-badge--away' : ''}${compact ? ' role-badge--compact' : fit === 'row' ? ' role-badge--row' : ''}${className ? ` ${className}` : ''}`} data-team-role-badge={role}
      data-team-role-away={away} title={state || word}>
      <Icon name={roleIcons[role]} className="size-3" />
      <span className={compact ? 'sr-only' : fit === 'row' ? '@max-[15rem]:sr-only' : 'max-md:sr-only'}>{word}</span>
      {state && <span className="sr-only">{`, ${state}`}</span>}
    </span>
  );
}
