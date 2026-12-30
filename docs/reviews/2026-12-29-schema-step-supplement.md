# One schema step for 0.3.112

gmktec-ubuntu/agent-69, 2026-12-29 (t-17354), for agent-305. The maintainer picked the features of 0.3.112 on 2026-12-29 (relayed by
agent-305); this is the one `.proto` step they need, so that each builder starts from published numbers. Nothing states a capability yet and
nothing sent today changes.

Written on main 8fdcc6460 with round 60 on it. Everything is additive. "Old" below means a version from before this step.

## Numbers

| Place | Highest in use | Held for others | This step takes |
| --- | --- | --- | --- |
| `CommandRequest` | 244 | 239 (ADR-0206, Proposed) | 245 |
| `CommandOk` | 119 | 115 (ADR-0206) | 120 |
| `Event` | 152 | none | none |
| `TaskChanged` | 7 | none | 8 |
| `LocalTaskBoardRow` | 12 | none | 13 |
| `TaskReviewDecide` | 4 | none | 5 |
| `LocalTaskReviewDecide` | 5 | none | 6 |
| `DispatchFailureReason` | 4 | none | 5 |

## Fields

| Record | Field | Writes | Reads | Old version |
| --- | --- | --- | --- | --- |
| ADR-0125 E, a Return with words | `TaskReviewDecide.return_note = 5`, `LocalTaskReviewDecide.return_note = 6` (string, at most 1,024 bytes, no control character but a line break, only with a Return). Capability `board.review_note.v1` of the board's writer: the hub, or a node with a board of its own. Signed for a node's board as `agora-local-task-review-v2`, only when there are words | the person's window or terminal client | the board's writer, for the next agent | would take the decision and drop the words, so none are sent to it: the window shows no field for them |
| ADR-0199 C, the agent's own pictures | `CommandRequest.agent_image_read = 245`: `AgentImageRead` { `string agent_id = 1; bytes attachment_id = 2; uint32 index = 3;` }. `CommandOk.agent_image_read = 120`: `AgentImageReadResult` { `string mime = 1; uint64 size = 2; uint32 total = 3; bytes data = 4;` }. Capability `chat.image_read.v1` of the node. `ChatEntry.attachments` (22) may then stand on an agent's entry too | a window that may read the conversation; the node answers | node; window | a node without it names no picture and is not asked. An old window draws the placeholder or nothing |
| ADR-0155 C, "reviews" in the change | `optional string reviews = 8` in `TaskChanged`, as `TaskSnapshot.reviews`; `optional string reviews = 13` in `LocalTaskBoardRow`, the only message that brings a machine's own card to a window. No capability | the board's writer | hub, window | not said: a window learns the link from its next snapshot, as now |
| ADR-0169 H, one card of a shared flow stopped | none: `FlowStop.task_id` (3) exists. Capability `flow.stop_task.v1` of the node | the owner's window | node | would end the whole flow, so the hub does not relay such a Stop to it |
| ADR-0169 I, "it never reached the agent" | `DISPATCH_FAILURE_REASON_NOT_DELIVERED = 5`. Capability `task.not_delivered.v1` of the hub | node (`BoardCall.dispatch_failure_reason`); the board's writer, in the history | hub, window | shows the general line |
| ADR-0140 A, a character or emoji for an agent | none. `UserSettingsGet.key` gets one more known key, `agent_looks`: { `"agora-agent-looks": 1`, `"looks"`: { `"<node>/<agent>"`: { `"id": "character:visor"`, `"at": <ms>` } } } | window | the same person's other windows | an old hub refuses the key (`protocol.invalid_message`, `field: key`): each window keeps its own choice |
| The replica feed | two comments: `ReplicaHello.schema_version` and `ReplicaTable.schema_version` are `REPLICA_SCHEMA`, not the database's version | | | |

## Decided on the way

1. **Words are refused, not dropped.** Until its build step, a hub or a node that gets a Return with words answers
   `protocol.capability_missing` (`board.review_note.v1`) and takes no decision. The hub relays such a decision only to a node that
   offers the capability. This is code of this step (agent-305).
2. **The old signature never stands for a decision with words.** `local_review::signed_message` makes no bytes for one;
   `signed_message_v2` makes none without words.
3. **No count of Returns.** `TaskFlowRun.loop_count` counts every way back, not only a person's Return. The window's sentence is one that is true at
   each Return, and no field is added (agent-305).
4. **Not in this step: `TaskReview.return_note` (8).** Whether the reason stays readable in the card's report is a question to the
   maintainer. Until the answer the number is free and named here.
   *2026-12-30:* the maintainer said yes; the field is there since then (ADR-0125 Amendment E, its note of that day).

## What each build step still owes

- ADR-0125 E: `return_note_ok` at the hub and at the node, before anything is written; the words go to the agent as untrusted text, into no log. Wherever they are shown or handed on, invisible
  and direction-changing characters get the same treatment as in any other text of a person: `return_note_ok` refuses control characters only.
- ADR-0199 C: the scope of the conversation, at the hub and at the node, at every request (this step refuses a person limited to projects
  and leaves the command unoffered); one answer for "not held", "no longer held" and "another agent's".
- ADR-0155 C: the hub drops `reviews` of a node's `TaskChanged` for a shared card, as it does `flow_run`; a window drops a link to the card itself.
  The cards that do not fit a snapshot go out as `TaskChanged` (`fitted_window_snapshot`): they carry the card's own link, with a test on a
  board that overflows, or exactly those cards would lose it. The hub bounds a row's link as it bounds the row's id.
- ADR-0169 H: a test that a Stop with `task_id` never reaches a node without the capability, and that the whole-flow Stop still does.
- ADR-0169 I: the node says UNSPECIFIED to a hub that does not state the capability.
- ADR-0140 A: the key in the hub's closed list (`user_settings::KEYS`), with its limit.
