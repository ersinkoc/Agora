- `agora quota project PROJECT [--share on|off] [--route ROUTE]... [--no-routes]` shows or sets whether a project's agents see the plan
  limits of its machines and which routes its work may use, and `agora quota group set|clear MACHINE KIND [GROUP] [--account ID]` names
  a machine's plan limit group; both run on the hub's machine and are signed by its terminal key (ADR-0156 slice 1, t-2286).
