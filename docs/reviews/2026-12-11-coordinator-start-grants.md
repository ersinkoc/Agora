# Standing permission for a project coordinator

[#1275](https://github.com/ersinkoc/Agora/issues/1275) asks for one coordinator to start helpers repeatedly on other machines.
ADR-0170 gives each target machine a signed permission for one requesting project. It includes who may start, the kinds and folders
the owner chose, the limits, and an end. The target checks it on every start. Compatible machines can use the standing permission for
a leader whose project is also registered there.

The target checks a remote request against its own team or the hub's statement of the requesting project. The hub sends that
statement only to machines that know the project, and the receiving node only accepts statements for projects it keeps. A target
that only knows another project therefore cannot verify the coordinator's leader role. On macOS, the signed 0.3.67 build also hid
the machine-card action because the capability did not reach the window. t-6280 fixed that on main in `de302a51d`.

The Team preset shows the current leader and offers machines that have a folder of that project. A team on a machine's own board
uses that machine. The owner picks a known folder and an installed kind per machine. Each grant uses the existing seven-day,
concurrency, hourly and quota defaults and leaves tool permission prompts on for helpers. The machine card still shows and ends the
permission. A machine with an existing grant directs the owner to its card.

## Decisions for the maintainer

| Question | Recommendation |
| --- | --- |
| May a leader coordinate on a target that has no folder of the requesting project? | Keep the current restriction until an ADR defines how the target receives and verifies that project's leader statement. |
| Should the permission belong to one exact agent run? | Keep this preset role-bound. Add an exact-run choice only after defining how the owner signs and revokes that identity. |
| Should the owner be able to renew a grant or keep it longer? | Keep the 30-day ceiling and consider an owner-initiated renewal reminder before changing grant duration. |
