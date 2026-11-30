# 0140. Agent names are kept the same on a person's devices
Status: Accepted
Date: 2026-11-30
Accepted: 2026-11-30 (the maintainer answered "evet" to the coordinator's list, whose item read: "Ajan adlarının bütün cihazlarda aynı
kalması: ikinci bir `UserSettings` anahtarı yeterli, değer zaten zaman damgalı." — keeping agent names the same on every device: a
second `UserSettings` key is enough, the value already carries times). The key name and the value's shape below were left to this ADR.

## Context

A person can give an agent a name of their own from the agent list (`apps/web/src/net/agentNames.ts`, `docs/ux/main-window.md`
"Rename"). The name is kept in that browser only, so the phone and another browser keep showing the automatic name
(`docs/backlog/follow-ups.md`, "Agent names on every device"). ADR-0113 decision 6 already gives each person a value per key on the hub
(`UserSettingsGet` / `UserSettingsSet`, `schema/agora/v1/settings.proto`): opaque bytes of at most 256 KiB, versioned, tagged per person,
with a closed set of keys that is `themes` today. The locally kept names already carry a time per name, so two devices can be merged.

## Decision

1. **A second key, `agent_names`.** The hub's closed set of `UserSettings` keys becomes `themes` and `agent_names`. No message changes
   shape and no new message is added: only the set of keys the hub accepts grows. Everything ADR-0113 decision 6 says of a value holds
   for this key too: per person (keyed by the session, owner, member or viewer alike), opaque to the hub, at most 256 KiB, versioned
   (`settings.stale`), tagged, limited to 60 writes a minute per person (one budget across both keys), audited with the key only.
2. **The value** is the window's own, JSON, format 1:
   `{ "agora-agent-names": 1, "names": { "<node>/<agent>": { "name": "<text>", "at": <ms> } } }`. A name is one line of plain text of at
   most 40 characters, checked again by every window that reads it (the same cleaning as a name typed in the list). An empty `name` is a
   removal mark: the person cleared the name (or forgot the agent) at `at`, so the clearing reaches the other devices instead of the name
   coming back from them. At most 500 entries, marks included; the oldest go first.
3. **Merging** is by agent, the entry with the later `at` wins (the hub's on a tie, so two devices never write their own over each
   other's), and a time is believed only up to the hub's now plus 5 minutes, as for themes. A value of a newer format is neither read
   nor written over; unknown top-level fields are written back as they were. A value with another person's tag replaces what the browser
   holds and nothing of the browser's is merged into it (ADR-0113's tag rule).
4. **Scope.** Only the person's own windows read the value. The hub does not read it, so the terminal client and other agents keep the
   automatic names; showing a person's names there would need the hub to keep names as data, which is not part of this decision.
5. **Older hubs** refuse the key (`protocol.invalid_message`, `field: key`) or the command: the window then keeps names in the browser,
   as before, and says nothing.

## Consequences

- A name given on the laptop shows on the phone after its next read (sign-in, coming back into view, the link coming back).
- Clearing a name, or forgetting an agent, leaves a mark in the value; marks count toward the 500 entries.
- No schema shape changes; the `settings.proto` comment and `docs/specs/protocol.md` name the second key, and a golden fixture adds a
  write under it.
