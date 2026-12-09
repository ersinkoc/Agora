# Source locale. Every user-facing string lives here; other locales translate these keys.
# Keys are kebab-case and namespaced by area.

app-name = Agora
agent-state-working = Working
agent-state-blocked = Needs you
agent-state-idle = Idle
agent-state-done = Done
agent-state-unknown = Unknown
approvals-pending = { $count ->
    [one] { $count } request needs your OK
   *[other] { $count } requests need your OK
}
nodes-connected = { $count ->
    [one] { $count } machine connected
   *[other] { $count } machines connected
}
