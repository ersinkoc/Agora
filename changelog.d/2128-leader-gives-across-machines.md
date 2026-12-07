- On a project shared across machines, the project's leader can give an open task to an agent on another machine (`task_give` with
  `machine/agent_id`), under the owner's permission (the Team tab's **Allow the leader…**, or `agora team grant`). The hub checks the leader's run and the permission, and the
  receiving machine checks the permission again with the owner's devices it trusts. That machine takes gives from leaders of other
  machines only when its policy says `team.leader_give = other_machines`, and a machine that asks for signed typing also needs a person's
  grant for that agent. All machines involved need this version (ADR-0155, t-2128).
