# ADR-0180: Report whether a message can wake the recipient

Status: Accepted; Amendment A Accepted 2026-12-25
Date: 2026-12-14

## Context

Issue #1286 reports delivery with no wake even after a leader was chosen. The current reach estimate lacks sender and first-turn context.

## Decision

Amend ADR-0147 C for direct messages from the bound leader of a project to a continued conversation. Allow that one case before its first turn, preserving every other local wake check. Recheck leadership and local policy at delivery. Prefer standby and hook delivery under ADR-0175. Never inject twice.
Use one node decision for reach, dispatch and logging. Report delivery separately from wake eligibility. Add a negotiated result with pending, woken or unread and a bounded reason (no leader, different leader, first turn, busy, local policy or unknown). Show the owner the same reason beside unread mail. A remote estimate with no current evidence stays unknown.

## Consequences and checks

Exercise local and shared projects, a leader change in flight, a fresh conversation, reconnect, active typing, disabled wake and a hook racing the terminal. Older peers keep ordinary delivery.

## Amendment A (Accepted 2026-12-25): the leader's message begins a fresh agent too

The maintainer, 2026-12-25: a freshly opened agent, or one opened as a helper, still could not be made to take its first message and
begin ("sıfırdan açılan ajanın veya alt ajan olarak açılan ajanın ilk mesajı alıp başlamasını tetikleyemiyoruz halen"). Asked which
messages may begin such an agent, the answer was "Liderden gelirse" (if it comes from the leader). t-15390.

The exception above no longer asks for a continued conversation: under the machine's leader rule (`mesh.wake_terminal = leader`, the
default) a direct message, question or handoff from the project's bound leader may begin the first turn of any terminal agent the rule
covers, one a person just opened included. This narrows point 3 of ADR-0147 Amendment C, which keeps holding for every other sender and
for posts to a channel. Every other check stays: the agent is idle and past its startup window, its box is empty, nobody typed in that
terminal for 2 minutes, leadership, consent and policy are read again right before the notice, and it is typed once.
