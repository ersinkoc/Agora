import { useContext } from 'react';
import { agentRoles, type AgentRoleV } from '../net/team';
import { TeamContext, type TeamSource } from './ProjectTeam';

const NONE: ReadonlyMap<string, AgentRoleV> = new Map();
// Worked out once per team source (its value changes with any team, agent or machine change), however many names ask.
const made = new WeakMap<TeamSource, ReadonlyMap<string, AgentRoleV>>();

/** t-5806: every shown agent's team role (`agentRoles`), by agent tile id, for the places that name an agent; empty without a team source. */
export function useAgentRoles(): ReadonlyMap<string, AgentRoleV> {
  const source = useContext(TeamContext);
  if (!source) return NONE;
  let roles = made.get(source);
  if (!roles) { roles = agentRoles(source.teams?.values(), source.agents, source.online); made.set(source, roles); }
  return roles;
}

/** t-5806: one agent's team role, by its tile id (`<node>/<agent>`); `undefined` when it has none. */
export const useAgentRole = (id: string | undefined): AgentRoleV | undefined => {
  const roles = useAgentRoles();
  return id ? roles.get(id) : undefined;
};
