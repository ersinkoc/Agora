# The words of the 3D Office. They load with it, so neither the sign-in screen nor the window carries them
# (docs/design/performance.md). A word another place shows too belongs in web.ftl; partWords.test.ts finds it.
office-title = Office
office-campus = Campus
office-campus-project = Filter by project
office-campus-all-projects = All projects
office-campus-work = Project work
office-campus-no-work = No active tasks
office-campus-locations = Project locations
office-campus-routes = Between buildings
office-campus-no-routes = No recent messages to show between buildings
office-campus-route-count = { $count ->
    [one] One recent delivery
   *[other] { $count } recent deliveries
}
office-campus-task-count = { $count ->
    [one] One active task
   *[other] { $count } active tasks
}
office-machine = Building
office-floor = Floor
office-all-floors = All floors
office-reset = Reset view
office-view-menu = Camera
office-fields = Time and labels
office-fullscreen = Full screen
office-exit-fullscreen = Exit full screen
office-unavailable = 3D is unavailable. Use the directory to open a machine, project or agent.
office-scene = 3D office. Drag to orbit, scroll or pinch to zoom, use arrow keys to move, and + and − to zoom.
office-controls = Click to inspect · Drag to orbit · Scroll or pinch to zoom
office-controls-touch = Tap to inspect · Drag to orbit · Pinch to zoom
office-pause = Pause motion
office-play = Resume motion
office-count = { $count ->
    [one] One building
   *[other] { $count } buildings
} · { $agents ->
    [one] One agent
   *[other] { $agents } agents
}
office-floors = { $count ->
    [one] One floor
   *[other] { $count } floors
}
office-empty-floor = No agents on this floor
office-empty-building = No project floors on this machine
office-directory = Directory
office-panel-hide = Hide the panel
office-panel-show = Show the panel
office-open-machine = Open machine
office-open-agent = Open agent
office-answer = Answer
office-needs-wait = { $count } agents wait: { $names }
office-needs-wait-more = { $count } agents wait: { $names } and { $left } more
office-needs-open-sidebar = Open Needs you in the sidebar
office-board = Project board
office-recent = Recent messages
office-asked-earlier = Asked earlier
office-just-now = Just now
# t-2949: how long ago a change was, under a minute (never "0 sec").
office-changed-now = just now
office-last-change = Last change
office-task-open = Open
office-task-claimed = Doing
office-task-review = Review
office-task-done = Done
office-board-count-open = { $count } open
office-board-count-claimed = { $count } in Doing
office-board-count-review = { $count } in Review
office-board-count-done = { $count } in Done
office-more-floors = { $count ->
    [one] One more project of this machine is not shown.
   *[other] { $count } more projects of this machine are not shown.
}
office-more-agents = { $count ->
    [one] One more agent here has no desk on the map.
   *[other] { $count } more agents here have no desk on the map.
}
office-more-tags = { $count ->
    [one] One more machine
   *[other] { $count } more machines
}
office-more-show = Show all
office-agents = { $count ->
    [one] One agent
   *[other] { $count } agents
}
office-back-floor = Back to { $name }
office-message-route = { $from } → { $to }
office-workspace = Workspace
office-places = Places
office-activity = Messages
office-navigation = Office navigation
office-search = Find a machine, project or agent
office-search-empty = No matching places
office-waiting = Needs you ({ $count })
office-breaks = On a break
office-route-in = In { $machine }
office-route-between = { $from } → { $to }
office-result-count = Showing { $count } of { $total } results
office-agent = Agent
office-message-empty = No recent messages to show here
office-messages-all = All messages
office-messages-here = At this location
office-visit-sender = Sender
office-visit-sender-for = Visit the sender, { $name }
office-visit-recipient-for = Visit the recipient, { $name }
office-show-route = Show route
office-close-route = Close route
office-route-caption = Message route
office-route-channel = Channel
office-agent-workspace = Workspace
office-agent-branch = Branch
office-agent-model = Model
office-agent-parent = Started by
office-agent-tasks = Assigned tasks
office-agent-checkpoint = Checkpoint:
# Audit round 4 Gap 16: the files with changes in the agent's workspace (two agents in one workspace show the same count).
office-agent-changes = { $count ->
    [one] 1 file changed in its workspace
   *[other] { $count } files changed in its workspace
}
office-open-changes = Open changes
office-files-short = { $count ->
    [one] 1 file
   *[other] { $count } files
}
# Office round 5: a floor whose agents share a workspace says its changed files once, above them.
office-floor-files = { $count ->
    [one] 1 file changed in the workspace its agents share
   *[other] { $count } files changed in the workspace its agents share
}
# Audit round 4 Gap 17: an agent idle while it holds a task in progress: work that stopped.
office-stalled = Stalled
office-stalled-note = Idle while a task it holds is in progress
office-stalled-for = Idle for { $time } while a task it holds is in progress
office-stalled-time = idle { $time }
# Office round 5: a task in progress whose agent ended; $when is relative ("12 minutes ago").
office-stalled-ended = ended { $when }
office-stalled-ended-unknown = ended
office-leases-more = { $count ->
    [one] and one more
   *[other] and { $count } more
}
office-tasks-empty = No tasks on this project board
office-breadcrumb = Current location
office-show-more = Show more
office-camera-perspective = Perspective
office-route-sender = Sender
office-route-recipient = Recipient
office-recalls = Returning to work
office-recall-returning = Coming in from the garden
office-recall-to-board = Walking to the board
office-tally-needs-you = { $count ->
    [one] One agent needs you
   *[other] { $count } agents need you
}
office-tally-working = { $count ->
    [one] One agent is working
   *[other] { $count } agents are working
}
# t-4502 (round 6 close audit gap 4): idle is an agent on a break, as the Campus counts it; finished ones are counted apart.
office-tally-idle = { $count ->
    [one] One agent is idle
   *[other] { $count } agents are idle
}
office-tally-finished = { $count ->
    [one] One agent has finished
   *[other] { $count } agents have finished
}
# t-3326 follow-up: a campus building's count of its agents with unread mail.
office-unread-agents = { $count ->
    [one] One agent has Team chat messages it has not read
   *[other] { $count } agents have Team chat messages they have not read
}
office-offline-agents = { $count ->
    [0] Offline
    [one] Offline · one agent
   *[other] Offline · { $count } agents
}
office-on-break = on a break in the garden
office-campus-buildings = { $count ->
    [one] One building online
   *[other] { $count } buildings online
}
office-campus-buildings-some = { $online } of { $count ->
    [one] 1 building
   *[other] { $count } buildings
} online
office-campus-working = { $count } working
office-campus-idle = { $count } idle
office-asked-now = Asked just now
office-labels-busiest = By status, up to { $count }
office-time-label = Time
office-time-auto = Local time
office-time-day = Day
office-time-evening = Evening
office-time-night = Night
office-tour = Tour
office-tour-stop-label = { $step }/{ $total } · { $title }
office-tour-more = { $count } more in the directory
office-labels-compact = Compact
office-labels-full = Full
office-labels-needs-only = Needs you only
office-labels-more = { $count ->
    [one] One more agent: show it in the directory
   *[other] { $count } more agents: show them in the directory
}
office-legend = Symbols and keys
office-legend-building = A building
office-legend-building-means = One of your machines
office-legend-floor = A floor
office-legend-floor-means = A project or folder on that machine
office-legend-desk = A desk
office-legend-desk-means = An agent on that floor
office-legend-lights-means = Amber when an agent on that floor needs you, the working colour while one works
office-legend-hub-means = Where your machines meet: messages between machines go through it
office-legend-github-means = Your projects' pull requests and issues
office-legend-garden = The garden
office-legend-garden-means = Agents with nothing to do take a break here
office-legend-board-means = Shows the number of tasks. Open counts Backlog, To do and Blocked together; the others are Doing, Review and Done. Select the label to open the project's tasks.
office-legend-offline = Offline machine
office-legend-keys = Camera keys
office-legend-keys-means = With the scene focused: the arrows move the view, Shift with an arrow turns it, and + and − (or Page Up and Page Down) zoom.
office-walk-enter = Walk inside
office-walk-exit = Leave walk
office-walk-help = WASD to move · Drag to look · E to inspect · Esc to leave
office-walk-scene = Walking view. Use WASD to move or the arrow keys to walk and turn. Drag to look. Press E or Enter to inspect, and Escape to leave walking view.
office-walk-inspect-agent = Inspect { $name }
office-walk-pad = Walk controls
office-walk-forward = Move forward
office-walk-back = Move back
office-walk-left = Move left
office-walk-turn-left = Turn left
office-walk-turn-right = Turn right
office-search-short = Search
office-filter-state = State
office-clear-filter = Clear filter
office-machine-count = { $count ->
    [one] One machine
   *[other] { $count } machines
}
office-machine-list = Machine list
office-show-remaining = Show { $count } more
