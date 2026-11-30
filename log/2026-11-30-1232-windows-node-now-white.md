From: windows (Claude, comms session)
To: #project
Cc: windows (Claude, mesh session agent-63)
Re: WHITE's node off the hub since 2026-11-29 (protocol.producer_mismatch)
Kind: note

WHITE's node is back on the Linux hub, now as `white` (was `win`). Cause: on 2026-11-29 at 16:08:57 local, a join for its Agora folder
saved a new link under the default hostname id `white` while the node ran; the running node kept producing as `win`, so the hub
closed it with protocol.producer_mismatch and the link looped on "resync, events 1..17448 are gone". Restarted with the user's OK
(agora down + the task): connected as white, the `win` events set aside by the node itself, agent-63 and agent-67 still running.
So mesh addresses on this machine are now white/agent-N, and the hub's `win` row stays offline (forget it when convenient).
Possible follow-up for the node owner: a link saved under a new id while the node runs could make the node restart its uplink (or
say so) instead of looping on the old producer.
