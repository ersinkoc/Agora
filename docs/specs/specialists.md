# Project specialists

[ADR-0185](../adr/0185-specialist-roles.md) adds separate messages in
`schema/agora/v1/specialists.proto`. The standalone types and signing format
do not by themselves enable either capability. A client must wait for the
writer to advertise support.

## team.specialists.v1

CommandRequest field 228 carries SpecialistRequest. CommandOk field 108
returns SpecialistCatalogue. A shared board uses an empty target. A local
board requires an explicit node that writes the project and has negotiated
the capability. Both writers use the existing TeamChanged version delta to
invalidate the owner's catalogue, including for changes without member
updates. This keeps private briefs out of the event stream.

The node uses local board store version 7 when a definition exists. A join
using ProjectTeam cannot carry definitions, so the node refuses that join
until the definitions are removed or a lossless transfer is supported.

Only the unscoped owner manages the catalogue. The writer checks project,
current run and team version before changing state. Each successful write
advances the same version as ordinary team edits. Reads return the complete
catalogue to the owner. Change notifications carry only the project, version
and local board node, never instructions. Refresh on reconnect.

A project has up to 32 definitions. A name has at most 48 Unicode scalar
values. Built-in names are reserved. Comparison uses NFKC, maps Turkish dotted
and dotless I to i, lowercases and ignores whitespace, hyphens and underscores.
Instructions are required and fit in 8192 UTF-8 bytes. The base is a built-in
role other than leader. Icon keys are code, check, board, chat, stack, palette,
search, branch, pencil, gauge, flow and files. Readers show a generic badge
for unknown keys.

Create omits the revision. The resulting team version becomes both id and
revision. Edit supplies the exact current pair, retains the id and advances
the revision. Edit and removal clear assignments to the old revision. Assign
and clear name the exact team identity, bound run and revision. The member
must already have the base role. A run exit clears the assignment. A legacy
role command cannot replace a specialist. Grants are independent.

Agents can request their own brief with `team_role(include_specialist=true)`.
The extra `specialist` field contains decimal strings for id and revision,
name, icon, instructions and instructions_author (owner), or null when no
assignment matches. The node checks the connection's original run against
its live process. On shared boards the node builds an internal
`team_role.specialists.v1` request from the verified run and ledger identity.
The writer checks both against the calling node's current announcement.
An older writer may refuse this request. Ordinary team reads remain available.
A role change notice asks the agent to read again and contains no brief.

## flow.specialists.v1

Advertised since ADR-0185 step 14 (t-9230): the hub in its `HUB_CAPABILITIES`, the unscoped owner's `Welcome` and its published
words, and a node that writes its own boards' teams on its link.
An unscoped owner sends `CommandRequest.specialist_flow_enable` (231). The answer uses
`CommandOk.flow` (102). A node must negotiate both `flow.specialists.v1` and
the usual `flow.v1` for its board or `flow.shared.v1` for a shared relay.
A missing capability refuses the request. Never retry as a plain `FlowEnable`.

`FlowChanged.specialist_pins` (9) accompanies the signed statement in the full
owner event and in `Snapshot.flows[].change`. Other windows receive neither.
An ordinary enable has no pins. A budget pause retains pins only for the same
flow digest and team version. Board handover remains unchanged.

Enable requires the usual valid flow statement at the next team version and
a nonempty list of pins sorted strictly by slot. Each pin names a slot bound
to a specific agent. The signing input starts with the ASCII bytes
`agora-flow-specialists-v1` and one zero byte. Append the usual flow message
as one length-prefixed field using the same encoding as the flow message.
For each pin append four more fields in order, the slot, decimal id, decimal
revision and raw 16-byte run id. The signature is in the enclosed statement.

The local record for a verified specialist enable starts with bytes 0 and 1
followed by the encoded SpecialistFlowEnable. Zero is an invalid protobuf tag,
so a legacy FlowStatement reader refuses the record. The prefix is not sent
on the wire. Decode a stored record within the existing 80 KiB limit. Check
its shape at issue time so a restart can display an expired flow. Reject
unknown record prefixes and noncanonical specialist records. Successful
decoding alone does not establish trust or current validity.

Match the complete stored record, including signature and pins,
before using a binding. At runtime compare the statement's team version, flow digest and
expiry with the installed flow. The statement version must follow the
expected team version. A later unrelated team edit leaves this check valid.
Replacing the flow invalidates old pins even when the TOML is identical.

Both writers run one rule, `agora_mesh::specialists::check_pins`, against the committed team: the installed flow
(team version, digest, expiry, exact stored record), a nonempty pin list, every pin's slot bound to an agent in the statement, the
member's exact assignment (specialist revision and run) and the run's liveness, as the writer sees it. It answers with the first
stale pin by name (`Flow`, `Record`, `NoPins`, `Slot`, `Assignment`, `NotLive`), never with text.

The hub installs a verified pinned enable on a shared board in one step (`Hub::shared_specialist_enable`, reachable from the wire
since step 14 turned `SPECIALISTS_ENABLED` on): the same checks as an ordinary enable, the owner's device signature taken over the
specialist message only, the pins held by the team as it is before the install (`pin_assignments`), and the team, the hub's flow
state and the stored events change together or not at all. The team keeps the complete enable record. The hub's step readers
(`still_vouched`, the runner's decoders) still read ordinary statements only; they were adapted with the step checks (steps 06 to
10) before step 14 advertised the capability.

A node does the same for the board it writes (`control::flow::flow_specialist_enable`, behind its own `SPECIALISTS_ENABLED`, on since step 14):
the specialist-domain signature (`Grants::flow_specialist_action`), the pins held by the team before the install, and each pinned run
running on this node now (the supervisor's live run, and the ledger's first run). The team keeps the complete enable record and the
local board store reads exactly that record back (a leading zero byte) after a restart. The node's step, claim, check and give readers
still read ordinary statements and are adapted with the step checks, so a pinned flow does not run on a node until then.

The relay to the machines of a shared project (step 05): the hub relays a pinned flow as the complete enable the owner signed
(`SpecialistFlowEnable`, never a `FlowEnable`), after the team statement, only to a machine that agreed both `flow.shared.v1` and
`flow.specialists.v1`; any other machine gets the statement and no flow, and no stop is relayed for the ordinary flow it keeps (that flow
ends by its expiry or the owner's own stop). A node keeps the relayed enable as the flow record (`HubTeams::take_specialist_flow`): the
signature is vouched in the specialist domain only, the version rules are the ordinary ones, a replacement ends the checks of the flow it
replaces even when the flow text is the same and only the pins differ, and a stop names it by its flow digest. The readers of carried
gives (`shared_flow`) return nothing for a pinned record; `shared_specialist_flow` reads it (steps 09a, 09b).

While `hub-teams.json` holds a pinned flow, the node saves its projects under `specialist_projects`. Older nodes require
`projects`. They refuse hub team statements for every project on that node and leave the file untouched when the key is absent.
Otherwise an ordinary flow restatement could overwrite a pinned record that an older node cannot decode. A current node also
protects a pinned record found under the old key before it takes any hub statement. The ordinary key is used again when no pinned
records remain. A current reader requires exactly one of these keys and refuses other top-level fields.

The hub's own runner reads a pinned flow (step 06) through one decoder (`stored_statement`) at every site that names the flow, keeps the
owner vouching for it in the specialist domain (`still_vouched`), and steps it through take, message, move and wait steps as an ordinary
flow. At a give (or a check, which follows one) the run pauses, refused, for the owner: nothing is given to an agent until the pins are
rechecked at dispatch (steps 08 and 09). A flow enabled again resumes its paused run only when its digest is the same and both are pinned
or both ordinary; a pinned flow over an ordinary one, or the other way round, starts afresh. The owner's stop of a task works as for an
ordinary flow.

**Fresh pins confirm the same flow** (t-15713, both boards). The run goes on at the same step, under the new pins, when the agent that
holds or reported its card is still the one named for every slot it had, or when nobody has the card (it is given to the agent the new pins
name). Otherwise the run ends there: the card stays with its agent, the flow does not take it again until the person puts it in To do, the card's
history says `agent_not_confirmed`, and the leader is told. So nothing such an agent reports, before the confirm or after it, takes a step
of the flow. One exception: while the work is under review the agent looked at is the reviewer, so fresh pins that keep the reviewer and
name another developer go on with the work the old one reported. That report was made under pins the owner had signed, and work sent back
goes to the new developer; a check after the review runs for the reviewer, in the review card, under the new statement (t-18585). A give still on its way to its machine when the flow is enabled again is refused at its claim, and the next pass
gives to an agent the new statement names. On a shared board a check that was out is made again, because its machine ended it with the old
pins; the machine runs it for the agent it gave the card to, on the run the fresh pins name (t-15835). The counts of a new enable apply as for any enable: a fresh number of tasks, the steps of the run and the checks of the last hour as they were.

Recheck the exact assignment and live run before dispatch, alongside all
existing permissions, budgets and reviewer independence checks. A stale
pin requires confirmation. Never substitute another member by base role.

A node's own board does the same (step 07): its flow driver reads the record through `agora_protocol::flow::record_parts` (an ordinary record
exactly as before), the guard before each step vouches for a pinned run in the specialist domain, the run pauses, refused, before any give
or check, no check is in force for a pinned flow, an answer to a check of one is dropped, and enabling the flow again resumes a run as on a
shared board. Steps 08 and 09 recheck the pins at dispatch and open the give.

A check that runs on a machine for a hub-written project (step 09b) is ended by that machine when its holder stops holding the task (the
agent restarted into a new run, or exited), with no answer: the machine asks again every 200 ms whether the board's holder is still that
agent, running in the project and, under a pinned flow, still on the pinned run (`Sources::holds`, the same look as at the start); three
looks in a row must say no, so a state that flickers for a moment ends nothing. The hub counts the unanswered check lost after the check's
own time plus 60 s, as for any lost answer. The hub's own pause of a run whose pins went stale sends the machine
nothing, so a restarted agent (a new run) is what ends the check there; a pin cleared in Team with no restart is seen by the machine only
when its statement or the run changes (follow-ups).

The hub's give of a pinned flow (step 08) is the first dispatch to a pinned agent. Under the hub's lock, the first failure pausing the run
(refused, for the owner, who confirms by enabling the flow again with fresh signed pins; a stale pin never moves to another member): the
record in force is exactly the signed enable and every pinned member holds exactly that specialist revision for that run now
(`check_pins`); each pinned run is running in the hub's view (its run id, not only its first run); the pinned agent's machine agreed
`flow.specialists.v1`; then the give's candidates for a pinned slot are that agent alone, before the ordinary checks (the machine's
`flow.shared.v1`, the plan limit, the rates). A slot with no pin is given as for an ordinary flow. A pinned check still waits for the owner
(step 09), and a machine of step 07 refuses a pinned give (it keeps no pinned flow to check it against). A pin that goes stale after the give
is dispatched does not undo a claim; the next give checks again.

A node takes a pinned give the hub carries (step 09a) by its own checks, in the specialist domain, against the pins the owner signed and
this node keeps whole: the same version, digest, expiry and trusted-device rules as an ordinary flow, the signature over the specialist
message only; then a pinned slot goes to the agent the statement names (node, agent, first run) and to no other member of its role, only
while that agent runs the pinned run now (`flow.stale_version` otherwise, `protocol.invalid_message` `agent_id` for another agent); a slot
without a pin is bound as for an ordinary flow; the machine's skip-permissions and rate rules follow, then the claim. **The revision is
the hub's check, not the node's.** The node keeps no specialist table, and nothing delivers specialist text to an agent yet; an edit of a
definition drops its assignments, but the owner may assign the new revision to the same running run, so the run id does not imply the
revision. The risk is bounded: definitions and assignments are owner-signed through the team writer, so a hub that errs or races can at
worst have the same owner-signed pinned agent and run work under another owner-signed revision of its role; it cannot widen what the
agent may do (identity and run, permissions and node limits stay node-checked). Having the node attest the revision once instructions are
delivered needs a team statement field (see `docs/backlog/follow-ups.md`).

The check of a pinned flow on a hub-written project (step 09b) has the same two halves as its give. The hub's runner makes the check only
while the owner's pins hold now (`pins_hold`, the same recheck as the give: expiry, `check_pins`, each pinned run running in the hub's
view) and the machine that runs it agreed `flow.specialists.v1`; otherwise the run waits for the owner. The node keeps the give it
recorded under a pinned flow (`flow_given_to` reads either kind of record) and starts the check only for that holder, judging the
statement in the domain of the flow it KEEPS (`vouch_flow`: the specialist domain for a pinned enable of this very statement, the ordinary
one otherwise, never the wire's), and only while a holder the owner pinned still runs the pinned run (`holds_pinned_run`: a restarted
agent holds no check). The node's own board is not part of this step: its pinned gives and checks stay paused (step 09c).

On the node's own board (step 09c-1) the node is the team's writer, so its pin check is the whole one, stricter than the hub-carried give's:
before a give and before a check, `check_pins` runs against the board's own team (the record in force is exactly the signed enable and each
pinned member holds exactly that specialist revision for that run), the member runs here under the identity the pin names (the ledger),
and its process runs the pinned run (the supervisor). A pin that does not hold pauses the run, refused, for the owner, who confirms by
enabling the flow again with fresh pins; no other member is ever given the card. The give's candidates are the slot's binding, an agent
identity, so a pinned slot names one agent. A pinned check is in force on the own board like an ordinary one, vouched in the specialist
domain by what the node keeps (`vouch_flow`), held only by a holder that still runs the pinned run (`holds_pinned_run`), and its answer
moves the run on. The pins are checked outside the board's lock (they ask the supervisor), so the board's commit that acts on the check (the give's claim, the check written as sent) is made only while the board still stands at the team version and flow record the decision was selected under (a pause for stale pins too: it is written only for that board); a team change in between (a specialist edited, assigned or cleared) refuses that commit, and the next pass checks the pins afresh. A give of a pinned slot also carries the pinned run in its tag (both for the own board and for the hub-carried give): it is not started for an agent that runs another run (read with the process list the dispatch goes on with), and a give held for a terminal agent (waiting for its turn) is dropped, its task given back, when a supervision round taken after it was held shows the agent running another run (a restart under the same id) or not at all. A structured agent's queued give is dropped with its adapter, as before (a restart ends the adapter and its queue). The run is read again, in the same supervisor guard that yields the terminal's input or prepares the adapter's submission, after the board claim (which can wait) and at the paste of a held give; a give that finds another run there is given back unstarted.

Step 10 (a node's own board): before every pass over a pinned flow with a run in hand, the pins are looked at (with no board lock held, the
supervisor being asked), so a run whose pins go stale is paused (refused) at ANY step, in any phase (a wait for the report included), and
a check it had running is ended; its late answer is dropped. While they hold nothing is written. A definite mismatch (another run, a
changed assignment, a replaced record) pauses at once; a pinned run merely not seen running (a process starting again) pauses only when
seen so again a pass later, and seen running in between starts the clock over. The pause is written only while the board still stands at
the team version and flow record the pins were looked at. The reason (which pin) is in the node's log only; a window cannot show it
without a schema change (follow-up t-9208). The owner confirms as before, by enabling the flow again with fresh signed pins; the same run
goes on. The hub's runner does the same on a shared board: before every step of a pinned flow with a run in hand, the pins are looked at as at a give or a check (the record in force, each member's exact revision and run, each pinned run running in the hub's view), and a run whose pins fail is paused (refused) at any step, a wait for the report included, even while a give of it is in flight (the claim of that give is refused too while its pins fail); the check's answer of such a run is taken as a refusal, so the run waiting on that check is paused in the same transaction and a later enable starts a new check. There is no grace for an agent not running: the team drops the assignment of a run that ended, so the look fails at once. The owner confirms by enabling again with fresh signed pins.
