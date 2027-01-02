# The words of Set up a flow, its editor and its templates (apps/web/src/flows/setupWords.ts), which come with the dialog and not with
# web.ftl. What the Flow page, the board or a refusal also says is in web.ftl.
flow-at-once = Tasks at once
# Set up a flow, in the list of machines: a machine that refuses what this device signs.
flow-machine-untrusted = Doesn’t trust this device yet, so it won’t act on a flow signed here.
flow-sign-preview-failed = The preview couldn’t be prepared. Choose “Start flow” again.
flow-machines-own = Open Manage to see how to set a machine’s permission.
flow-setup-title = Set up a flow
flow-setup-signed = Signed with this device’s key
flow-setup-replaces = This replaces { $name }. Tasks it already gave stay with their agents.
flow-setup-replaces-keep = Tasks it already gave stay with their agents.
flow-setup-changed-elsewhere = This flow was changed after you opened Set up. Signing here replaces that change.
flow-setup-start-again-current = Start again from the current flow
flow-setup-sent-in-force-newer = The flow you sent before the link was lost is in force now. Your newer changes are still here; Start flow signs them.
flow-sign-changed-elsewhere = The flow was changed after you opened Set up; this replaces that change.
flow-setup-place = With the flows in force
flow-setup-place-add = { $count ->
    [one] Add it beside the flow in force
   *[other] Add it beside the { $count } flows in force
}
flow-setup-place-replace = Replace { $name }
flow-setup-replaces-all = This replaces every flow in force: { $names }. Tasks they already gave stay with their agents.
flow-sign-beside = Runs beside { $names }.
flow-sign-replaces-all = Replaces every flow in force: { $names }.
flow-setup-from = Start from
flow-setup-from-template = A template
flow-setup-from-paste = Paste
flow-templates-title = Templates
flow-draft-failed = The tests failed. Their output is below.
flow-draft-reviewed = A task passed its review.
flow-draft-tested = A task passed its tests and your review.
flow-draft-coverage-failed = The tests failed or cover less than 80% of the lines. The output is below.
flow-draft-covered = A task passed its coverage check and its review.
flow-draft-late = A task has been in progress for two hours without a report.
flow-draft-unblocked = A task that was given back is done and passed your review.
flow-draft-returned = The person returned this work. Read the task again: it may have been changed. Say in your report what is different now.
flow-template-lead-dev-review = Develop, test, review
flow-template-lead-dev-review-about = A developer does the task, the tests must pass, a reviewer looks at it, then you decide.
flow-template-dev-review = Develop and review
flow-template-dev-review-about = A developer does the task and a reviewer looks at it, then you decide. No command runs.
flow-template-dev-tests = One developer, tests decide
flow-template-dev-tests-about = A developer does the task and the tests must pass, then you decide. No reviewer.
flow-template-coverage-review = Tests with coverage, then review
flow-template-coverage-review-about = Like develop, test, review, but the tests must also cover at least 80% of the lines.
flow-template-timed-dev-review = Develop and review, with a time limit
flow-template-timed-dev-review-about = Develop and review, and the leader is told when a task goes two hours without a report.
flow-template-unblock = Unstick given-back tasks
flow-template-unblock-about = Takes the tasks an agent gave back with a reason and gives them to a developer again, then you decide.
flow-setup-reset-confirm = Replace these edits with the template?
flow-setup-reset-go = Replace
flow-setup-reset-keep = Keep edits
flow-setup-text = The flow as text
flow-setup-edit-text = Edit as text
flow-setup-show-steps = Show the steps
flow-setup-checks-where = { $count ->
    [one] Step { $steps } runs on the machine of the agent that holds the task.
   *[other] Steps { $steps } run on the machine of the agent that holds the task.
}
flow-setup-limits = Limits
flow-setup-limit-tasks = Tasks
flow-setup-limit-steps = Steps a task
flow-setup-limit-checks = Checks an hour
flow-setup-limit-for = For
flow-setup-skip-off = Off: the flow skips them.
flow-setup-skip-on = On: the flow may give them tasks too.
flow-setup-only-these = Only these signed steps run. Changing the flow later requires setting it up again.
flow-setup-warn-no-machines = No machine can receive tasks yet. In a machine’s { machine-flow-title }, choose “{ machine-flow-give }” or “{ machine-flow-check }”.
flow-setup-warn-part-off = { $part } runs on { $machines }, where flow work is off. In { machine-flow-title }, choose “{ machine-flow-give }” or “{ machine-flow-check }”.
flow-setup-warn-no-checks = { $count ->
    [one] No machine allows checks yet. For step { $steps }, set the task holder’s machine to “{ machine-flow-check }”.
   *[other] No machine allows checks yet. For steps { $steps }, set the task holder’s machine to “{ machine-flow-check }”.
}
flow-setup-warn-part-no-checks = { $count ->
    [one] { $part } can receive work on { $machines }, where checks are disabled. Under { machine-flow-title }, choose “{ machine-flow-check }” so step { $steps } can run there.
   *[other] { $part } can receive work on { $machines }, where checks are disabled. Under { machine-flow-title }, choose “{ machine-flow-check }” so steps { $steps } can run there.
}
flow-sign-title = Sign and start “{ $name }”?
flow-sign-identity-device = Signed with this device ({ $device }) · project { $project } · { $name } ({ $sha })
flow-sign-identity = Signed with this device · project { $project } · { $name } ({ $sha })
flow-sign-replaces = Replaces { $name } ({ $state }).
flow-sign-replaces-left = Replaces { $name } ({ $state }, { $left }).
flow-sign-left-hours = { $hours } h left, until { $time }
flow-sign-left-hm = { $hours } h { $minutes } min left, until { $time }
flow-sign-left-min = { $minutes } min left, until { $time }
flow-sign-take = Takes
flow-sign-take-label = Step { $n }: { $column }, labelled “{ $label }”
flow-sign-take-any = Step { $n }: { $column }, any label
flow-sign-checks = Checks
flow-sign-checks-none = None
flow-sign-check-step = Step { $n }:
flow-sign-check-meta = folder { $dir } · { $seconds } s
flow-sign-check-env = env: { $names }
flow-sign-check-env-clean = clean environment (PATH, HOME)
flow-sign-check-exit0 = passes at exit 0
flow-sign-check-context = Each check runs as that machine’s user in the agent’s working folder, with the agent’s confinement if it has one (and not at all where the machine cannot apply it), without asking for your OK, with a cleared environment (PATH, HOME, and any variables listed above).
flow-sign-limits-line = { $tasks } { $tasks ->
    [one] task
   *[other] tasks
} · { $steps ->
    [one] 1 step
   *[other] { $steps } steps
} a task · { $checks ->
    [one] 1 check
   *[other] { $checks } checks
} an hour
flow-sign-until = until { $time }
flow-sign-part-role = { $role } ({ $agents })
flow-sign-holder-running = { $who } — running
flow-sign-holder-stopped = { $who } — not running
flow-sign-skip-on = Agents that act without asking may be given work.
flow-sign-skip-off = Agents that act without asking are skipped.
flow-sign-says = What it says
flow-sign-says-none = None
flow-sign-message = Step { $n } to { $to }: “{ $text }”
flow-sign-back-note = Step { $from } → { $to }: “{ $note }”
flow-sign-back-note-tail = Step { $from } → { $to }: “{ $note }” + check output
flow-sign-actions = On its own
flow-sign-actions-line = May take up to { $tasks } { $tasks ->
    [one] new task
   *[other] new tasks
}, give work to the bound parts, move cards, and send messages. On a board without Review, a back edge can reopen a card its own run gave and give it again; a card in Review stays with a person, and the flow cannot accept a Review.
flow-sign-machines-none = None
flow-sign-machine = { $machine } ({ $choice })
flow-sign-stop-label = Stopping
flow-sign-stop-line = Stop any time from the board’s flow bar or the Flow page (Stop). Work already given stays with its agents.
flow-sign-stop-many = Stop any time from the Flow page. Work already given stays with its agents.
flow-sign-stale = This confirmation has timed out. Review it again before signing.
flow-sign-go = Sign and start
flow-setup-start = Start flow
flow-setup-failed-title = The flow was not started.
flow-setup-part-idle = { $part } has no running agent
flow-setup-part-again = { $part }: give the role to the agent’s current run
flow-setup-part-none = Choose who does { $part }
flow-part-who-more = { $agent } on { $machine } (+{ $count } more running)
flow-take-matches = { $count ->
    [0] no matching open tasks now
    [one] 1 matching open task now
   *[other] { $count } matching open tasks now
}
flow-setup-more-steps = More steps below
flow-part-choose = Who does { $part }
flow-part-roles = Roles
flow-part-agents = One agent
flow-part-not-running = not running
flow-part-again = running again, but its role is still with its earlier run
flow-part-nobody = nobody has this role
flow-part-refused-skip = This agent acts without asking: giving tasks to it will be refused. Tick “Also give tasks to agents that act without asking” below, or choose another agent.
flow-part-choose-one = choose who does it
flow-running-free = Acts without asking
flow-running-label = Running agent for { $role }
flow-running-pick = Choose a running agent
flow-running-keeps = { $agent } gets the { $role } role on the team and keeps the role even if you leave without starting the flow. Only this agent will do this part.
flow-part-other = Choose another
flow-refused-at = Step { $step }
flow-refused-at-num = Step { $n }
flow-refused-too-large = the flow is longer than 64 KiB
flow-refused-not-toml = The flow text couldn’t be read. Copy the full text from the flow file and paste it again.
flow-refused-format = the first line must say format = 1
flow-refused-unknown-key = “{ $key }” is not part of a flow
flow-refused-missing = “{ $key }” is missing
flow-refused-argv = The command is missing or incomplete. Enter the program name first, then each option separately.
flow-refused-invalid = “{ $key }” is not right
flow-refused-duplicate = two steps are called { $step }
flow-refused-unknown-step = “{ $key }” leads to a step that is not there
flow-refused-unknown-slot = “{ $key }” names a part the flow does not list
flow-refused-edge = “{ $key }” cannot go that way with its limit or output
flow-refused-branch = a check must lead to its “If the check passed”, and only a check may
flow-refused-unreachable = no step leads to it
flow-setup-text-refused = The text is not a flow yet
flow-setup-give-accepted = Step { $n } gives the task to an agent after you accept it. Accepted work is done, so remove that step
flow-setup-move-given = Step { $n } moves the task away right after it is given to an agent. Add a step before it that waits for the agent, or remove it
flow-setup-review-off = Review is off for this project, and this flow waits for your Review decision
## t-6175: Set up a flow's steps, editable (docs/ux/flows.md "Editing a flow").
flow-edit-comments = Changing the steps here writes the text again, without its comments (#).
flow-edit-anyway = Change anyway
flow-edit-refused = Not changed: { $reason }
flow-edit-up = Move up
flow-edit-down = Move down
flow-edit-add = Add a step after
flow-edit-remove = Remove
flow-edit-kind-give = Give it to an agent
flow-edit-kind-wait = Wait
flow-edit-kind-check = Run a check (with pass/fail)
flow-edit-kind-move = Move it on the board
flow-edit-kind-message = Send a message
flow-edit-kind-ask = Wait for its Review
flow-edit-kind-take = Take the next task
flow-edit-column = Column
flow-edit-label = Which cards
flow-edit-label-hint = Only { $column } cards with this label are taken.
flow-take-any-warning = Takes ANY card in { $column }, with any label. Add a label to take only some.
flow-edit-slot = To
flow-edit-wait-for = Until
flow-edit-wait-reported = It is reported
flow-edit-wait-given-back = It is given back
flow-edit-wait-review-decided = Its Review is decided
flow-edit-seconds = After (seconds)
flow-edit-command = Command
flow-edit-dir = Folder (. = project folder)
flow-edit-timeout = Time limit (seconds)
flow-edit-more-in-text = Its settings and the number it reads change in Edit as text.
flow-edit-to = To
flow-edit-to-leader = The leader
flow-edit-to-person = You
flow-edit-text = Text
flow-edit-new-message = The flow reached this step.
flow-edit-ask-for = Asks for
flow-edit-ask-review = Its Review
flow-edit-ask-go-on = Go on?
flow-edit-way-next = Then
flow-edit-way-check = Then, by its result
flow-edit-way-if-true = If it passed
flow-edit-way-if-false = If it failed
flow-edit-way-given-back = If it is given back
flow-edit-way-timeout = If the time runs out
flow-edit-way-returned = If it is returned
flow-edit-way-exhausted = When the times are used up
flow-edit-way-none = Nothing else
flow-edit-max = At most
flow-edit-times = { $count ->
    [one] once
   *[other] { $count } times
}
flow-edit-note = Note
flow-edit-tail = Add the check’s output
flow-edit-drag = Drag to move this step
flow-edit-drag-end = Drag onto the step this way goes to
# ADR-0185. The person chooses the role and the agent together.
flow-specialist-use = Use { $role } with this agent. If the role changes or the agent restarts, the flow waits for you.
flow-specialist-agent-only = Use the agent without this role
flow-specialist-stale = Check the specialist for { $part }. The current assignment is unavailable. Choose again to continue.
flow-specialist-unavailable = { $part } needs { $who }. The agent is unavailable. Check the connection or choose another agent.
flow-specialist-session = { $who } is running in a different session. Choose again for { $part } to continue.
flow-specialist-revised = The “{ $role }” role for { $who } has changed. Choose again for { $part } and review the instructions.
flow-specialist-assignment = The confirmed assignment for { $part } is unavailable for { $who }. Choose again to continue.
flow-specialist-review = Review the specialist and the instructions for this part. This gives no extra permissions.
flow-edit-text-required = Edit this flow as text. It is too long to save from the visual editor.
flow-draft-offline = This machine is not connected. Your draft stays open, and you can start it once the machine is back.
flow-draft-reconnecting = This machine has reconnected. Your draft is still here, and you can start it once the machine’s information has arrived.
