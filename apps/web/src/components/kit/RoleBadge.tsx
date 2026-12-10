import { t } from '../../i18n';
import type { TeamRoleName } from '../../net/team';

/** Why a role's agent is not the one at work now: its run is not the one the team bound, or its machine is not connected. */
export type RoleAway = 'not-running' | 'offline';

/** t-5806: a role in words, as a picker's quiet hint or a name's tooltip says it: "Leader", "Leader not running", "Developer: Offline". */
export function roleWords(role: TeamRoleName | undefined, away?: RoleAway): string | undefined {
  if (!role) return undefined;
  const word = t(`team-role-${role}`);
  if (!away) return word;
  return role === 'leader' ? t(`team-leader-${away}`) : t('team-role-badge-away', { role: word, state: t(`team-state-${away}`) });
}

// t-5806 (ADR-0155): an agent's team role beside its name, wherever the agent is named. The leader is the one emphasized, filled with the
// accent; the other roles are quiet outline chips. `away`: the role is kept but its agent is not running there now (or its machine is
// offline): a dashed, muted chip whose tooltip says so. On a narrow screen (or `compact`) it shows one letter; the word stays its name for
// screen readers. `fit="row"`: the word while the row it is in (the nearest `@container`) is at least 15rem wide, the letter below that
// (the sidebar's agent row, beside t-5849's 13rem/17rem steps). No role, no chip.
export function RoleBadge({ role, away, compact, fit, className }: { role?: TeamRoleName; away?: RoleAway; compact?: boolean; fit?: 'row'; className?: string }) {
  if (!role) return null;
  const word = t(`team-role-${role}`);
  const state = away && roleWords(role, away);
  const tone = role === 'leader' ? 'role-badge--leader' : 'role-badge--quiet';
  return (
    <span className={`role-badge ${tone}${away ? ' role-badge--away' : ''}${compact ? ' role-badge--compact' : fit === 'row' ? ' role-badge--row' : ''}${className ? ` ${className}` : ''}`} data-team-role-badge={role}
      data-team-role-away={away} title={state || word}>
      <span className={compact ? 'sr-only' : fit === 'row' ? '@max-[15rem]:sr-only' : 'max-md:sr-only'}>{word}</span>
      {state && <span className="sr-only">{`, ${state}`}</span>}
      <span aria-hidden className={compact ? undefined : fit === 'row' ? 'hidden @max-[15rem]:inline' : 'hidden max-md:inline'}>{t(`team-role-${role}-letter`)}</span>
    </span>
  );
}
