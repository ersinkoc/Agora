# The terminal client (ADR-0043). UI vocabulary: machines, "Needs you", "Finished" (docs/ux/visual-language.md).
tui-connecting = Connecting to { $hub }…
tui-lost = The connection to { $hub } was lost. Trying again…
tui-no-answer = { $hub } does not answer. Trying again…
tui-kept-off = macOS keeps `agora` off your local network. Allow it in System Settings > Privacy & Security > Local Network. Trying { $hub } again…
tui-session-ended-local = You were signed out. Run “agora tui” again to sign in.
tui-session-ended = You were signed out. To sign in again, run “agora hub login” on the machine your Agora runs on and start “agora tui” with the new code.
tui-signin-failed-local = Could not sign in to Agora on this machine. Run `agora` again; `agora status` shows whether it is running and where its log is.
tui-signin-failed = Your Agora did not accept the code. Make a new one with "agora hub login".
# t-6158: a code sign-in from another machine to an Agora with a screen password.
tui-password-prompt = Screen password for { $hub } (not shown as you type):
tui-password-needs-terminal = This Agora asks for its screen password, and it can only be typed in a terminal. Run the command again in one; nothing was sent.
tui-signin-failed-password = Your Agora did not accept the code or the screen password. The code may be wrong, expired or already used ("agora hub login" makes a new one), or the password may be wrong.
tui-signin-too-many = Too many wrong tries from this machine. Try again in { $minutes ->
        [one] 1 minute
       *[other] { $minutes } minutes
    }, with a new code from "agora hub login".
tui-signin-too-many-unsaid = Too many wrong tries from this machine. Wait at least a minute (each further wrong try makes the wait longer, up to an hour), then try again with a new code.
tui-need-hub = Tell me where your Agora is: run this on the machine it runs on, or pass --hub HOST:PORT --ca FILE --code CODE. If you have none yet, run `agora` to set it up here.
tui-quit-hint = Ctrl-C to quit
tui-header = Agora · { $online } of { $total } machines online · { $agents } agents running
tui-attention = Needs you
tui-nothing-waiting = Nothing is waiting for you.
tui-asks = { $agent } asks: { $action }
tui-asks-start = { $agent } ({ $agent_kind }) on { $node } asks to start { $kind } in { $folder }{ $worktree ->
        [true] , in its own workspace
       *[other] {""}
    } (depth { $depth }). Its first prompt:
tui-asks-start-outside = { $agent } ({ $agent_kind }) on { $node } asks to start { $kind } in { $folder }, outside its own folder{ $worktree ->
        [true] , in its own workspace
       *[other] {""}
    } (depth { $depth }). Its first prompt:
tui-asks-start-remote = { $agent } ({ $agent_kind }) on another machine, { $origin }, asks to start { $kind } here on { $node } in { $folder }{ $worktree ->
        [true] , in its own workspace
       *[other] {""}
    } (depth { $depth }). Its first prompt:
tui-start-remote-once = Answering here allows this one start. To let it start more without asking, answer from the window.
tui-started-by = started by { $agent }
tui-started-by-on = started by { $agent } on { $machine }
tui-blocked = { $agent } is waiting for you
tui-machines = Machines
tui-online = online
tui-offline = offline
# t-6183: an offline machine whose certificate ended; it joins again with a new code (agora hub code, then agora node enroll there).
tui-join-again = needs to join again (its certificate ended)
tui-last-seen = last seen { $unit ->
        [s] { $n } s
        [min] { $n } min
        [h] { $n } h
       *[d] { $n } d
    } ago
tui-no-agents = No agents yet. Start one in the web app or with "agora agent start".
tui-state-working = Working
tui-state-needs-you = Needs you
tui-state-idle = Idle
tui-state-finished = Finished
tui-state-failed = Failed
# A running agent whose machine is not connected: what it last did is not known now (the window's agent-machine-away).
tui-state-unreachable = Machine away
tui-agent-on = on { $machine }
tui-agent-on-in = on { $machine } in { $folder }
tui-agent-changes = { $files } { $files ->
        [one] file
       *[other] files
    } changed · +{ $plus } −{ $minus }
tui-agent-tokens = { $input } in · { $output } out
tui-agent-cost = { $amount } { $currency } so far
# ADR-0123 decision 4: what an agent runs on, in its row ("model · effort") and in its details.
tui-agent-model = { $model }
tui-agent-model-effort = { $model } · { $effort }
tui-agent-model-line = Model: { $model }
tui-agent-model-unknown = Model not known
tui-agent-provider = Provider: { $provider }
tui-agent-settings = Launch settings: { $settings }
tui-provider-anthropic = Anthropic
tui-provider-openai = OpenAI
tui-provider-google = Google
tui-provider-mistral = Mistral
tui-provider-xai = xAI
tui-provider-deepseek = DeepSeek
tui-provider-alibaba = Alibaba
tui-provider-moonshot = Moonshot
tui-state-unknown = Unknown
tui-no-project = (no project)
tui-hint-answer = Press y to allow, n to deny the first request above.
# An answer key pressed for a request that was not on the screen, or came there a moment ago: nothing was sent.
tui-look-again = Look again, then press.
tui-allowed = Allowed.
# ADR-0101: an answer the agent remembers. The session words are the ADR's, for a kind known to drop it when its session ends; no kind is
# marked so yet, so the "-kept" words are shown.
tui-allowed-always = Allowed for this session.
tui-allowed-always-kept = Allowed always; the agent remembers it and decides for how long.
tui-allow-always-not-offered = This request can only be allowed once.
tui-allow-once-not-offered = This agent offers no single answer for this request: A in the request box (Alt+A in its tab opens it) allows it for the rest of its session.
tui-allow-once-not-offered-kept = This agent offers no single answer for this request: A in the request box (Alt+A in its tab opens it) allows it always, and the agent remembers it.
tui-denied = Denied.
tui-not-trusted-at = This device is not trusted by that machine yet. On that machine, in the folder of { $binary }, run: { $command }   Or press { $key-ask } to ask another device of yours to approve this one (fingerprint { $fingerprint }).
tui-not-trusted-at-any = This device is not trusted by that machine yet. On that machine, in the folder of { $binary }, run: ./agora node trust { $id } { $key }   (.\agora.exe on Windows). Or press { $key-ask } to ask another device of yours to approve this one (fingerprint { $fingerprint }).
tui-not-trusted = This device is not trusted by that machine yet. On that machine run: agora node trust { $id } { $key }   (if `agora` is not found there, run it in the folder of the agora program: ./agora, or .\agora.exe on Windows). Or press { $key-ask } to ask another device of yours to approve this one (fingerprint { $fingerprint }).
tui-device-name = Terminal on { $host }
tui-device-asked = Asked. Approve this terminal ({ $fingerprint }) on another device of yours that your machines trust: in the window, or with v in its terminal client.
tui-devices-none-waiting = None of your devices needs your OK. This terminal's fingerprint: { $fingerprint }
tui-device-cannot-vouch = No machine trusts this terminal yet, so it cannot confirm another device.
tui-device-card =
    { $name } asks to be trusted on your machines.
    Fingerprint: { $fingerprint } (compare it with the one that device shows)
    It will be trusted where this terminal is trusted: { $machines }
    Press y to approve it with this terminal's key, any other key to cancel.
tui-device-approved = Approved { $name }. Each machine checks your confirmation before showing the device as trusted.
tui-approval-not-taken = Your answer was not taken.
tui-approval-answered-allowed = That request was already answered: it was allowed. This answer changed nothing.
tui-approval-answered-denied = That request was already answered: it was denied. This answer changed nothing.
tui-approval-answered = That request was already answered or has ended. This answer changed nothing.
tui-answer-failed = Could not send your answer ({ $code }).
tui-hint-open = Tab: next agent · Enter: open it · x: stop it · s: start one (Ctrl-] comes back)
tui-opening-failed = Could not open that terminal ({ $code }).
tui-usage = { $input } tokens in · { $output } out
tui-chat-you = You
tui-chat-older-failed = Earlier messages could not be loaded ({ $reason }). Scroll down and up again to retry.
tui-chat-agent = { $agent }
tui-chat-tool = ran { $text }
tui-chat-plan = Plan
tui-chat-diff = changed { $path }
tui-chat-input = ›
tui-chat-hint = Type a request and press Enter · /mode or /model followed by a name switches · Ctrl-] goes back
# ADR-0106: in place of the hint and the line to type on, in a viewer's window (the hub refuses a viewer's request or switch).
tui-chat-watching = You can watch here. Sending requests and switching the mode or model need a member's role · Ctrl-] goes back
tui-chat-mode = mode { $mode }
tui-chat-model = model { $model }
tui-chat-context = context { $percent }%
tui-notice-turn_failed = (the turn failed, error { $rpc_code }; its provider may have refused the request) { $stderr_tail }
tui-notice-turn_stopped = (the agent stopped its turn: { $stop_reason })
tui-notice-agent_silent = (silent for a while, writing errors) { $stderr_tail }
tui-notice-turn_empty = (the turn ended without a word; its provider may have refused the request) { $stderr_tail }
tui-notice-agent_exited = (the agent stopped, step { $stage }, exit code { $exit_code }: { $stderr_tail })
tui-notice-agent_refused = (the agent refused to start, step { $stage }, error { $rpc_code }: { $detail })
tui-notice-no_answer = (the agent did not confirm it got this request within { $waited_ms } ms; it may still be working on it)
tui-notice-prompt_unsure = (Agora restarted while this prompt was being sent; it is not certain that the agent got it, so it was not sent again)
tui-notice-line_too_long = (one message from the agent was too large for Agora to read, so it is missing here; if it asked for permission, it was refused)
tui-notice-output_dropped = (the agent kept running while Agora restarted; { $bytes } bytes of its output were lost)
tui-notice-restarting = (the agent stopped unexpectedly; Agora is starting it again, attempt { $attempt })
tui-notice-resumed = (resumed: the conversation goes on here)
tui-notice-started_again = (started again as a new session; the earlier conversation is kept on the machine)
tui-notice-inbox_notice = (Agora told the agent that messages from other agents are waiting for it)
tui-notice-told_to_carry_on = (Agora told the agent to check where it stopped, then carry on)
tui-notice-gave_up = (the agent stopped unexpectedly again after { $restarts } restarts, last exit code { $exit_code }; Agora stopped starting it again)
tui-notice-gave_up-no_code = (the agent stopped unexpectedly again after { $restarts } restarts; Agora stopped starting it again)
tui-notice-history_not_saved = (this conversation could not be saved on its machine; the agent keeps working, but later turns may be missing after a restart)
tui-notice-skip_permissions_refused = (the agent was set to act without asking, which this machine does not allow; Agora stopped it)
tui-notice-other = (the agent reported { $code })
tui-option-switched = Switched.
tui-option-unknown = The agent does not offer { $id }. It offers: { $ids }
tui-option-confirm = In { $id } the agent acts without asking you. Type the same line again to switch anyway.
tui-stopped = Stopped.
tui-stop-failed = Could not stop it ({ $code }).
tui-stop-confirm = Stop { $agent }? Press y to stop it, any other key to cancel.
tui-forget-confirm = Remove { $agent } from the list? Press y to remove it, any other key to cancel.
tui-stop-helpers = It started { $count } helpers that still run. Press lowercase n within 30 seconds to keep them running. Any other key or no answer stops them too.
tui-send-failed = Could not send it ({ $code }).
tui-agent-no-answer = The agent did not confirm it got this. Wait a moment, and send it again only if nothing happens.
tui-answer-no-answer = The agent did not take your answer in time. The request is still open: wait a moment and answer again.
tui-agent-exited = The agent stopped, so it did not get this. Start the agent again.
tui-start-pick = Start which agent on { $machine }? Press its number, any other key cancels.
tui-start-pick-page = Start which agent on { $machine }? Press its number, n for the next page ({ $page } of { $pages }), any other key cancels.
tui-start-item = { $n }  { $name }
tui-start-item-last = { $n }  { $name }  (last time)
tui-start-group-untested = Untested (from the public agent list, not yet tried in Agora)
tui-start-none = No agent is installed on { $machine }.
tui-start-signed-only = { $name } downloads its program when it starts, so the machine starts it only when this device signs the start: press { $key-folder } and choose its folder.
tui-start-missing-item = { $name } (`{ $program }`)
tui-start-missing = Not found on this machine: { $names }. The machine cannot find their programs in its PATH. Install them there, or start Agora on that machine from a terminal where they run.
# An agent's name where two of a machine's kinds share it, with how it runs ("Antigravity · chat").
tui-kind-named = { $name } · { $runs }
tui-kind-runs-terminal = terminal
tui-kind-runs-chat = chat
tui-start-nowhere = No machine with a project is online.
tui-started = Started { $agent }.
tui-helper-started = Started Helper: { $agent }.
tui-helper-started-terminal = Started Helper: { $agent }. It runs in a terminal, so its first message is not sent to it. Type it yourself if you need it.
tui-helper-started-brief = Started Helper: { $agent }. Its first message goes to it once it is ready.
tui-helper-first-typed = Helper's first message was typed into { $agent }'s input box but could not be confirmed there, so it was not sent. It is still there: finish it there.
tui-helper-no-kind = None of the agents Helper suggests is installed on { $machine }. Add one there, or start another agent with { $key-folder }.
tui-helper-no-preset = Helper cannot be started by this build.
tui-start-failed = Could not start it ({ $code }).
tui-start-role = Your role does not let you start agents here. Ask the owner if you need to.
tui-resume-role = Your role does not let you start this agent again. Ask the owner.
tui-cost = about { $usd } USD
tui-grant-ask = That machine wants your OK before it lets you do this. Press y to allow it for one hour, any other key to cancel.
tui-grant-ask-typing = Allow this window to type into { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-grant-ask-prompt = Allow this window to send messages to { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-grant-ask-stop = Allow this window to stop { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-grant-ask-mode = Allow this window to change the mode of { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-grant-ask-model = Allow this window to change the model of { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-granted = Allowed for one hour.
tui-split-answer = y allows, n denies the first request
tui-split-answer-read = q goes back, then y allows it and n denies it
tui-tab-answer = Alt+Y allows it, Alt+N denies it
tui-chat-answer = Alt+Y allows it, Alt+N denies it · what you type stays in your draft
tui-tab-answer-always = Alt+Y allows it, Alt+A allow always for this session (asks first), Alt+N denies it
tui-tab-answer-always-kept = Alt+Y allows it, Alt+A allow always (asks first; the agent remembers it), Alt+N denies it
tui-tab-answer-always-only = Alt+A allow for the rest of its session (asks first; it offers no single answer), Alt+N denies it
tui-tab-answer-always-only-kept = Alt+A allow always (asks first; it offers no single answer), Alt+N denies it
tui-chat-answer-always = Alt+Y allows it, Alt+A allow always for this session (asks first), Alt+N denies it · what you type stays in your draft
tui-chat-answer-always-kept = Alt+Y allows it, Alt+A allow always (asks first; the agent remembers it), Alt+N denies it · what you type stays in your draft
tui-chat-answer-always-only = Alt+A allow for the rest of its session (asks first; it offers no single answer), Alt+N denies it · what you type stays in your draft
tui-chat-answer-always-only-kept = Alt+A allow always (asks first; it offers no single answer), Alt+N denies it · what you type stays in your draft
tui-chat-answer-first = Answer the request first (Alt+Y allows, Alt+N denies); your draft is kept.
tui-view-asked = ! A request waits for you: q goes back to answer it
tui-request-choices = The agent asks you to choose:
tui-request-allow = Allow answers: { $item }
tui-request-files = It changes:
tui-request-locations = Other locations the agent mentioned
tui-request-unknown = The agent did not say what it wants to do.
tui-request-short = The request was shortened. Some details may be missing.
tui-request-more = and { $count } more
tui-request-item = • { $item }
tui-request-cut = Part of the agent's request was shortened. You can allow this request only once.
tui-request-cut-deny = Part of the agent's request was shortened.
tui-request-answer = y allows it · n denies it · any other key leaves it waiting
tui-request-answer-always = y allows it · A allows it always for this session · n denies it · any other key leaves it waiting
tui-request-answer-always-kept = y allows it · A allows it always (the agent remembers it) · n denies it · any other key leaves it waiting
tui-request-answer-always-only = A allows it for the rest of its session (it offers no single answer) · n denies it · any other key leaves it waiting
tui-request-answer-always-only-kept = A allows it always, the agent remembers it (it offers no single answer) · n denies it · any other key leaves it waiting
tui-always-label = In its own words: “{ $label }”
tui-always-warning = If you allow it always, the agent keeps the answer until its session ends.
tui-always-warning-kept = If you allow it always, the agent decides what that covers and how long it keeps the answer, possibly longer than this session.
tui-always-too-small = The window is too small to show the whole request and what “always” means, so nothing was sent. Make it larger, then answer again.
tui-request-review-needed = Press the same key again to review the whole request.
tui-request-confirm-once = y Allow once
tui-request-confirm-always = A Allow always
tui-request-confirm-deny = n Deny
tui-note-copy = c copies the command · any key closes this
tui-note-close = Any key closes this.
tui-copied = Copied the command to the clipboard.
tui-copied-text = Copied { $count ->
        [one] one character
       *[other] { $count } characters
    } to the clipboard.
tui-split-asks-start = asks to start { $kind }
tui-split-card-more = … { $count } more lines: press Enter to read all
tui-split-read-first = Read the whole request before allowing it: press Enter.
tui-reader-keys = j / k or the arrows scroll · space goes a page down · q goes back
tui-reader-keys-short = q Back · ↑↓ Scroll
tui-split-pick = Pick an agent on the left
tui-split-no-screen = Opening its terminal…
tui-split-status = { $online }/{ $total } { $total ->
        [one] machine
       *[other] machines
    } · { $agents } { $agents ->
        [one] agent
       *[other] agents
    } · { $waiting } { $waiting ->
        [one] needs you
       *[other] need you
    }
tui-split-keys = ↑↓ choose · Enter open · s start · f folder · x stop · u resume · d remove · a ask · v devices · q quit
# ADR-0106: a viewer's list shows only the keys that read.
tui-split-keys-viewer = ↑↓ choose · Enter open · a ask · q quit
tui-split-chat = No terminal: Enter opens its conversation
tui-folder-title = Start an agent in a folder on { $machine }
tui-folder-keys = ↑↓ choose · Enter open · ⌫ up · Space start here · m machine · Esc cancel
tui-folder-keys-short = ↑↓ pick  Enter open  ⌫ up  Space start  m machine  Esc back
tui-folder-projects = Your projects on this machine
tui-folder-projects-keys = ↑↓ choose · Enter open · m machine · Esc cancel
tui-folder-git = git
tui-folder-empty = No folders here.
tui-folder-more = … more folders than shown (the first { $n })
tui-folder-unsupported = That machine cannot list its folders yet (update it).
tui-clock-off = That machine took the request as expired. Try again; if it happens again, check the clock on this device and on that machine.
tui-folder-failed = Could not open that folder ({ $code }).
tui-folder-role = Your role does not let you choose this folder. Ask the owner.
# ADR-0106: a key that changes something, pressed in a viewer's window. Nothing was sent.
tui-viewer-watching = You can watch here. Starting, stopping and answering requests need a member's role. Ask the owner.
tui-folder-identity = This folder's project changed since an agent last ran here. Press y to start anyway, any other key to cancel.
tui-forgot = Removed from the list.
tui-forget-running = It is still running: stop it first ({ $key-stop }).
tui-forget-failed = Could not remove it: { $reason }
tui-forget-action = removing the agent
tui-interrupted = stopped with its machine
tui-tree-resume = stopped { $key-resume }/{ $key-again }
tui-tree-again = stopped { $key-again }
tui-paused = paused
tui-paused-resume = paused · { $key-resume } resume · { $key-again } start again
tui-paused-again = paused · { $key-again } start again
tui-tree-paused = paused { $key-resume }/{ $key-again }
tui-tree-paused-again = paused { $key-again }
tui-interrupted-resume = stopped with its machine · { $key-resume } resume · { $key-again } start again
tui-interrupted-again = stopped with its machine · { $key-again } start again
tui-resumed = { $agent } is running again.
tui-resume-not-interrupted = Only an agent that is paused or that stopped with its machine can be resumed ({ $key-resume }) or started again ({ $key-again }).
tui-resume-failed = It did not start: { $reason }
tui-resume-cannot = It cannot continue its own conversation. { $key-again } starts it again in its folder (a new conversation).
tui-resume-confirm = Press { $key-resume } again within 5 seconds to resume { $agent }.
tui-again-confirm = Press { $key-again } again within 5 seconds to start { $agent } again in its folder (a new conversation).
tui-interrupted-running = still running from before its machine's restart · { $key-stop } stops it
tui-resume-still-running = Its process from before the restart is still running. Stop it with { $key-stop } first, then resume it.

# ADR-0059: launch options (manifest `[[launch.option]]` labels)
option-skip-permissions = Don't ask
setting-provider = Provider
setting-model = Model
setting-effort = Effort
tui-start-setting = { $name }: { $value }
tui-start-how-it-acts = How it acts
tui-start-does-not-ask = If you allow it, this helper runs commands and changes files without asking you first, for as long as it runs.
tui-start-approval-confirm-skip = Let the helper act without asking? With "{ $name }" it runs commands and changes files without asking you first, for as long as it runs. Press s to start it without asking; any other key, y included, keeps asking.
option-ask = Ask before acting
tui-start-acts = How should it act? Press its number; Enter or any other key asks before acting.
tui-start-confirm-skip = Let the agent act without asking? With "{ $name }" it runs commands and changes files without asking you first, for as long as it runs. Press y to start without asking; any other key keeps asking.
tui-badge-no-ask = does not ask
tui-badge-no-ask-session = does not ask this session
tui-badge-no-ask-session-detail = Acts without asking you first, until it ends or is switched back
# ADR-0155 (t-11227): an agent's team role after its name; the leader's star is part of its words, never a colour alone.
tui-role-leader = ★ Leader
tui-role-developer = Developer
tui-role-reviewer = Reviewer
tui-role-communications = Communications
tui-role-board-keeper = Board keeper
tui-badge-asks-less = asks less
# ADR-0154: which conversation a start in a folder begins with.
tui-session-question = Which conversation should it start with? Press its number; Enter starts a new one.
tui-session-new = New conversation
tui-session-untitled = Conversation without a title
tui-session-open = open in Agora as { $agent }
tui-session-interrupted = stopped by a restart, held by { $agent }
tui-session-recent = written to a moment ago, may be open in another terminal
tui-session-failed = The earlier conversations could not be listed ({ $code }). A new one can still start.
tui-session-page = Page { $page } of { $pages }. Press n for the next.
tui-session-held = That conversation is open in Agora as { $agent }. Go to that agent instead; nothing was started.
tui-session-held-interrupted = That conversation belongs to { $agent }, which a restart stopped. Resume that agent instead; nothing was started.
tui-session-not-found = Could not open this conversation. Check the original folder and account, then choose again.
tui-session-in-use = An agent on this machine already has that conversation open. Nothing was started.
# ADR-0094: a person runs an agent by hand in this Shell.
tui-runs-inside = { $name } in Shell

## A chat agent's tool call in words (as the web window says it)
tui-tool-read = Read
tui-tool-edit = Edit
tui-tool-run = Command
tui-tool-search = Search
tui-tool-fetch = Web page
tui-tool-delete = Delete
tui-tool-move = Move
tui-tool-think = Thinking
tui-tool-other = Step
# ADR-0161: what a working agent without a task is doing now, from its machine's words (path, tool and step are the agent's own).
tui-activity-read = Reading { $path }
tui-activity-read-none = Reading files
tui-activity-edit = Editing { $path }
tui-activity-edit-none = Editing files
tui-activity-delete = Deleting { $path }
tui-activity-delete-none = Deleting files
tui-activity-move = Moving { $path }
tui-activity-move-none = Moving files
tui-activity-search = Searching { $path }
tui-activity-search-none = Searching
tui-activity-run = Running a command in { $path }
tui-activity-run-none = Running a command
tui-activity-think = Thinking
tui-activity-think-none = Thinking
tui-activity-fetch = Fetching { $path }
tui-activity-fetch-none = Fetching a page
tui-activity-other = Working on { $path }
tui-activity-other-none = Using a tool
tui-activity-tool = Using { $tool }
tui-activity-step = { $step }

## The app shell (ADR-0063 stage 2)
tui-app-keys-tree = { $key-commands } commands · Enter open · { $key-quit } quit · { $key-next } next that needs you · y / n answer · { $key-start } start · { $key-folder } folder · { $key-stop } stop · { $key-resume } resume · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-remove } remove · { $key-ask } ask · { $key-devices } devices · Tab next part · { $key-details } details
tui-app-keys-tree-calm = { $key-commands } commands · Enter open · { $key-quit } quit · { $key-next } next that needs you · { $key-start } start · { $key-folder } folder · { $key-stop } stop · { $key-resume } resume · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-remove } remove · { $key-ask } ask · { $key-devices } devices · Tab next part · { $key-details } details
tui-app-keys-tree-viewer = { $key-commands } commands · Enter open · { $key-quit } quit · { $key-next } next that needs you · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-ask } ask · Tab next part · { $key-details } details
tui-app-keys-terminal = Ctrl-] or F12 back to the list · Your keys go to the agent · { $key-commands-tab } commands · { $key-tabs } tabs · { $key-mouse-tab } mouse
tui-app-keys-terminal-viewer = Ctrl-] or F12 back to the list · You are watching: your keys are not sent · { $key-commands-tab } commands · { $key-tabs } tabs · { $key-mouse-tab } mouse
tui-app-keys-terminal-waiting = It needs you: Alt+Y allows · Alt+N denies · Ctrl-] or F12 back to the list · { $key-commands-tab } commands
tui-app-keys-inspector = Tab next part · Esc back to the list · { $key-commands } commands
tui-app-keys-palette = Type to filter · ↑↓ choose · Enter run · Esc close
tui-app-mouse-on = mouse on ({ $key-mouse } releases it to select text)
tui-app-mouse-off = mouse off ({ $key-mouse } takes it back)
tui-app-no-agent = Choose an agent on the left and press Enter to see its terminal here.
tui-app-welcome-title = Pick up where you left off
tui-app-welcome-start = Start an agent
tui-app-welcome-running = Running now
tui-app-welcome-none = No agent is running yet.
tui-app-welcome-search = Search and commands
tui-app-welcome-next = Jump to the next agent that needs you
tui-app-tabs-waiting = { $count } waiting · Ctrl-] { $key-next }
tui-app-scrolled = ↑ { $count ->
        [one] one line back
       *[other] { $count } lines back
    } · type to go back down
tui-app-self-terminal = This tab is the terminal this client runs in, so its size is left alone (sizing it would shrink this window each time).
tui-app-no-screen = This agent's terminal is opening.
tui-app-no-screen-unreachable = Your Agora cannot be reached yet, so this agent's terminal cannot open. The client keeps trying.
tui-app-tree-empty = No agents yet.
tui-app-palette-title = Commands
tui-app-palette-none = Nothing matches.
tui-app-cmd-open = Open { $name }
tui-app-cmd-next = Go to the next agent that needs you
tui-app-cmd-allow = Allow the request that waits (y)
tui-app-cmd-allow-always = Allow the request that waits, always for this session… (asks first)
tui-app-cmd-allow-always-kept = Allow the request that waits, always… (asks first; the agent remembers it)
tui-app-cmd-deny = Deny the request that waits (n)
tui-app-cmd-start = Start an agent ({ $key-start })
tui-app-cmd-folder = Start an agent in a folder ({ $key-folder })
tui-app-cmd-helper = Start Helper in a folder
tui-app-cmd-stop = Stop the selected agent ({ $key-stop })
tui-app-cmd-resume = Resume the selected agent ({ $key-resume })
tui-app-cmd-again = Start the selected agent again ({ $key-again })
tui-app-cmd-remove = Remove the selected agent ({ $key-remove })
tui-app-cmd-review = See what the selected agent changed ({ $key-changes })
tui-app-cmd-files = Browse the selected agent's files ({ $key-files })
tui-files-empty = This folder is empty.
tui-files-keys = ↑↓ choose · Enter open · ⌫ up · q or Esc back
tui-files-file-keys = ↑↓ scroll · Space / b a page · g / G top / end · ⌫, q or Esc back to the folder
tui-files-binary = A binary file ({ $size }): not shown.
tui-files-failed = Could not read it ({ $code }).
tui-files-private = private
tui-files-secret = Kept private: it may hold a secret
tui-review-files = { $count ->
        [one] one file changed
       *[other] { $count } files changed
    }
tui-review-none = Nothing changed yet.
tui-review-hidden = Changed, content hidden (+{ $added } -{ $removed }). Kept private: it may hold a secret
tui-review-unread = { $count ->
        [one] One of the { $total } changed files has
       *[other] { $count } of the { $total } changed files have
    } no lines here: there were too many changes to read at once.
tui-review-status-added = added
tui-review-status-modified = changed
tui-review-status-deleted = deleted
tui-review-status-renamed = renamed
tui-review-keys = ↑↓ scroll · Space / b a page · g / G top / end · q or Esc back
tui-review-keys-unread = ↑↓ scroll · n / p pick a file not shown · Enter read it alone · q or Esc back
tui-review-read-failed = Could not read that file alone ({ $code }).
tui-review-read-unnamed = This file's name cannot be sent to the machine; open it in the web window.
tui-review-nowhere = This agent has no folder or workspace to show changes for.
tui-review-failed = Could not read its changes ({ $code }).
tui-app-cmd-ask = Ask your other devices to approve this terminal ({ $key-ask })
tui-app-cmd-devices = Approve a device that waits ({ $key-devices })
tui-app-cmd-grant = Allow typing for 1 hour if the machine refused ({ $key-grant })
tui-app-cmd-mouse = Turn the mouse on or off
tui-app-cmd-inspector = Show or hide the details
tui-app-cmd-close = Close this tab
tui-tab-closed-view = Closed the tab.
tui-tab-closed = Closed the tab. { $agent } keeps running; { $key-stop } stops it.
tui-app-cmd-quit = Quit
tui-app-old-machines = { $count ->
        [one] One old machine
       *[other] { $count } old machines
    } (not seen for a day)
tui-app-cmd-cleanup = Clean up old machines
tui-cleanup-none = No old machines: every machine was seen within a day.
tui-cleanup-title = { $count ->
        [one] Clean up one old machine?
       *[other] Clean up { $count } old machines?
    }
tui-cleanup-explain = Forgotten machines and their finished agents leave every window. What they did stays in the history and the costs. A machine that connects again comes back.
tui-cleanup-keys = y forgets them · r forgets them and refuses them if they connect again · any other key keeps them
tui-cleanup-done = { $count ->
        [one] Forgot one machine.
       *[other] Forgot { $count } machines.
    }
tui-cleanup-failed = Could not forget a machine ({ $code }); { $count } forgotten before it.
# ADR-0106: "Clean up old machines" chosen by a member or a viewer. Nothing was sent.
tui-cleanup-role = Only the owner can clean up old machines. Nothing was sent.
tui-app-start-read = Request read. y allows, n denies.
tui-app-start-read-first = Press y to read the whole request.
tui-tab-answer-start = Alt+Y read or allow · Alt+N deny · Ctrl-] or F12 back to the list · { $key-commands-tab } commands
tui-tab-answer-deny = Alt+N deny · Ctrl-] or F12 back to the list · { $key-commands-tab } commands
tui-tab-answer-back = Ctrl-] or F12 back to the list · { $key-commands-tab } commands
tui-tab-answer-read-first = Press Alt+Y to read the whole request.
tui-tab-answer-reader = q goes back, then Alt+Y allows and Alt+N denies
tui-app-card-more = … { $count } more lines

# ADR-0088: a machine saw a server listening. The terminal cannot show the page; the window's Preview opens it.
tui-preview-suggested = { $agent } says its app is on port { $port } ({ $machine }). Open it from Preview in the window.
tui-preview-suggested-started = { $agent } started a server on port { $port } ({ $machine }). Open it from Preview in the window.
tui-app-cmd-open-offered = Open the address an agent asked to open
tui-open-url-offered = { $agent } wants to open { $address }. { $key-open-url } opens it here.
tui-open-url-offered-loopback = { $agent } wants to open { $address } on its machine. Open it from Preview in the window.
tui-open-url-offered-elsewhere = { $agent } wants to open { $address }. Open it from the window: this terminal runs on another computer.
tui-open-url-elsewhere = Open { $address } from the window: this terminal runs on another computer.
tui-open-url-opened = Opened { $address }
tui-open-url-not-opened = Could not open { $address } on this computer.
tui-open-url-gone = { $address } is no longer offered. Ask the agent to open it again.
tui-open-url-failed = Could not open { $address } ({ $code }).
tui-open-url-none = No agent is asking to open an address.
tui-preview-suggested-machine = Port { $port } was reported on { $machine }. Open it from Preview in the window.

# ADR-0065: the owner's card for a machine that asks to join (the same words as the web's pair-*).
tui-pair-machine-title = A new machine wants to join
tui-pair-browser-title = A browser wants to sign in
tui-pair-name = Name
tui-pair-system = System
tui-pair-address = Address
tui-pair-number = Number
tui-pair-machine-compare = Compare with the number on the new machine. Approve only if they are the same.
tui-pair-browser-compare = Compare with the number on that browser. Approve only if they are the same.
tui-pair-expires = Runs out in { $time }
tui-pair-ran-out = This request has run out. The new machine can ask again.
tui-pair-offline = Not connected right now. You can answer once the connection is back.
tui-pair-replace-off = Replace the existing machine: no. A machine named "{ $name }" has already joined.
tui-pair-replace-on = Replace the existing machine: yes. "{ $name }" has already joined, and the old one loses its access.
tui-pair-confirm = Do the two numbers match exactly?
tui-pair-keys = a approves, d denies, Esc leaves it for later
tui-pair-keys-taken = a approves, r changes Replace, d denies, Esc leaves it for later
tui-pair-keys-confirm = y: yes, they match. Any other key goes back.
tui-pair-asked = ! A machine wants to join: press { $key-pair } to read it
tui-pair-asked-more = ! { $count } machines want to join: press { $key-pair } to read the first
tui-pair-none = No machine is asking to join.
tui-pair-answer-sent = Answer sent.
tui-pair-denied = Denied. Nothing was given to that machine.
tui-pair-gone = That request has already ended.
tui-pair-failed = The answer could not be sent ({ $code }).
tui-pair-result-approved = { $name } was approved and is joining.
tui-pair-result-denied = { $name } was denied.
tui-pair-result-expired = The request from { $name } ran out.
tui-pair-result-closed = The request from { $name } was cancelled.
tui-app-cmd-pair = Read a machine's request to join ({ $key-pair })
tui-link-confirm = Link: { $url } (Ctrl+click it again to open)
tui-link-opened = Opened { $url }
tui-link-failed = Could not open { $url }. Copy it from the terminal instead.
tui-typing-needs-ok = Ctrl-] then { $key-grant }: allow typing into { $agent } for one hour. It needs your OK first.
tui-typing-lost = What you typed last may not have reached this machine. Look at the screen before you type it again.
# The same where the line below the screen is too narrow for it: at most 53 columns, what an 80-column window leaves for it.
tui-typing-lost-short = Typing may be lost. Look before you type it again.
# ADR-0095: a project's board and "Give to an agent" in the terminal client.
tui-app-cmd-board = Open the board of the selected agent's project ({ $key-board })
tui-board-no-project = The selected agent has no project, so there is no board to show.
tui-board-title = Project: { $project }
tui-board-project-machine = { $project } · { $machine }
tui-board-empty = No tasks yet. Tasks that agents add for this project appear here.
tui-board-col-backlog = Backlog ({ $count })
tui-board-col-doing = Doing ({ $count })
tui-board-col-done = Done ({ $count })
tui-board-col-backlog-empty = Nothing waiting.
tui-board-col-doing-empty = Nothing in progress.
tui-board-col-done-empty = Nothing finished yet.
# t-945: a task held by an agent on a machine where this person does not hold the project.
tui-board-owner-elsewhere = An agent on another machine
tui-board-untitled = Untitled task
tui-board-more = and { $count } more
tui-board-group-column = Stage
tui-board-group-agent = Agent
tui-board-group-machine = Machine
tui-board-filter-all = All
tui-board-no-agent = Unassigned
tui-board-no-machine = No machine yet
tui-board-unseen-agent = An agent you cannot see
tui-board-unseen-machine = A machine you cannot see
tui-board-no-matches = No tasks match the filters.
tui-board-status-backlog = Backlog
tui-board-status-doing = Doing
tui-board-status-review = Review
tui-board-status-done = Done
tui-board-card-held =
    { $count ->
        [one] 1 file held
       *[other] { $count } files held
    }
tui-board-flow = Flow · { $name } · { $state }
tui-board-flow-many = Flows ({ $count }) · { $flows }
tui-board-flow-interrupted = Flow · { $state } · { $name }
tui-board-flow-still = Standing still
tui-board-flow-refusing = Machines that don’t trust the signing device: { $machines }
tui-board-flow-running = Running
tui-board-flow-budget-spent = Budget spent
tui-board-flow-stopped = Stopped
tui-board-flow-expired = Expired
tui-board-flow-tasks = up to { $limit } tasks
tui-board-flow-tasks-of = { $used } of { $limit } tasks
tui-board-flow-checks = up to { $limit } checks an hour
tui-board-flow-checks-of = { $used } of { $limit } checks this hour
tui-board-flow-stop-keys = x stop its flow run · X stop the flow
tui-board-flow-stop-keys-many = x stop the flow for this card · X choose a flow to stop
tui-board-flow-stop-pick-title = Choose a flow to stop
tui-board-flow-stop-pick-keys = ↑↓ choose · Enter choose this flow · Esc back
tui-board-flow-stop-run-title = Stop the flow run of "{ $title }"?
tui-board-flow-stop-run-body = { $name } skips this task until you put it in To do. Work already given stays with its agent. Other tasks go on.
tui-board-flow-stop-all-title = Stop the flow { $name }?
tui-board-flow-stop-all-body = Stops this flow from taking or moving tasks until you start it again. Work already given stays with its agent.
tui-board-flow-stop-confirm-keys = Press y to stop it, any other key to keep it.
tui-board-flow-stopped-run = Stopped the flow run of this task.
tui-board-flow-stopped-all = Stopped the flow.
tui-flow-stop-refused = The flow was not stopped. If it is still paused at its task limit, update Agora on the machine that keeps this board, then try again.
tui-flow-ended = This flow is no longer running.
tui-flow-stop-forbidden = You can’t stop this flow. Ask the owner to stop it.
tui-flow-task-ended = The flow is no longer running on this task.
tui-board-flow-no-run = This task has no flow run to stop.
tui-board-flow-none = No flow is running.
tui-board-controls = G group: { $group } · a agent: { $agent } · M machine: { $machine }
# t-10886: the board's find line (`/`): words that each match a task's number, title, labels, parent's title, agent or machine.
tui-board-find = / filter
tui-board-find-text = / filter: { $text }
tui-board-find-keys = Type a task's number, title, label, agent or machine · Enter keeps the filter · Esc clears it
tui-board-lane = { $name } ({ $count })
tui-board-keys = ↑↓ choose · q back · Enter/g give · m offer · r report · c conversation · f files · h history · S settings
tui-board-keys-viewer = ↑↓ choose · q or Esc back · c conversation · f files · h history
tui-board-local-keys = ↑↓ choose · q back · r report · c conversation · f files · h history
tui-board-local-give-keys = ↑↓ choose · q back · Enter/g give · r report · c conversation · f files · h history
tui-board-partial = Only part of the task board is shown.
tui-board-local-give-unavailable = The machine that keeps this board cannot give its tasks to an agent yet.
tui-board-frozen = This board is read-only while it moves to the shared board.
tui-board-backlog-only = Only a task in Backlog can be given to an agent.
tui-machine-name-id = { $name } · { $id }
tui-give-title = Give to an agent
tui-give-pick-hint = Running agents of { $project }. Helpers are listed under the agent that started them.
tui-give-none = No agent of { $project } is running on a connected machine that can take tasks. Start one first.
tui-give-pick-keys = ↑↓ choose · Enter choose this agent · Esc back
tui-give-none-keys = Esc back
tui-give-row-detail = { $kind } on { $machine }
tui-give-row-helper = Helper · { $kind } on { $machine }
tui-give-confirm-title = Give this task to { $agent }?
tui-give-field-task = Task: { $value }
tui-give-field-agent = Agent: { $value }
tui-give-field-kind = Kind: { $value }
tui-give-field-machine = Machine: { $value }
tui-give-field-project = Project: { $value }
tui-give-confirm-no-ask = { $agent } acts without asking: it works on this task without asking you before it changes files or runs commands.
tui-give-confirm-body = The agent gets the task as a message. It waits while the agent is busy or unsent words are left in its terminal. The agent keeps its own settings, and anything that needs your OK still asks you.
tui-give-confirm-keys = Press g to give the task, n or Esc to go back.
tui-give-sent = Sent to { $agent }.
tui-give-queued = Sent to { $agent }. It waits while the agent is busy or has unsent words.
tui-give-failed = The task was not sent ({ $code }). Try again.
tui-give-refused-paste = This agent's terminal program cannot take a pasted task. Choose another agent, or type the task into it yourself.
tui-give-refused-waiting = This agent already has a task waiting. Wait until the agent takes it, or choose another agent.
tui-give-refused-limited = You tried to give { $limit } tasks to agents in the last minute. Wait a moment, then try again.
tui-give-refused-grant = This machine still needs your permission first. Nothing was sent.
tui-give-refused-offline = That machine is not connected right now.
tui-give-refused-local-board = The task was not assigned. Reopen the board. If it is still unavailable, check the machine that stores it.
tui-give-refused-forbidden = You are not allowed to give tasks to this agent.
tui-give-refused-other-project = That agent does not belong to this task's project.
tui-give-target-gone = That agent stopped, was closed or left this project. Nothing was sent; choose another agent.
tui-give-machine-unsupported = That agent's machine cannot take tasks yet; it may need an update. Nothing was sent.
tui-give-grant-declined = The machine's permission was not given, so nothing was sent. You can try again.
tui-grant-ask-give = Allow this window to give board tasks to { $agent } for one hour? That is all it allows. Press y to allow it, any other key to cancel.
tui-give-too-small = This terminal is too small to show the whole confirmation, so the task cannot be given here. Make the window larger, or press n or Esc to go back.

# ADR-0113 step 3: themes in the terminal client. The theme list (t, or "Theme…" in the commands) and its problems; the problems use
# the web window's wording (web.ftl theme-error-*), so both clients say the same thing about the same file.
tui-app-cmd-theme = Theme… ({ $key-theme })
tui-app-cmd-last-reply = Copy last reply… ({ $key-last-reply })
tui-app-cmd-read-files = Refresh the changes and files shown ({ $key-read-files })
tui-theme-title = Theme
tui-theme-folder = Theme files go in { $folder }. A theme file in use is read again when it changes.
tui-theme-keys = ↑↓ choose · Enter use this theme · q or Esc back
tui-theme-terminal = Your terminal's colours
tui-theme-terminal-hint = No theme: the window is drawn in the colours your terminal shows.
tui-theme-name-dark = Dark
tui-theme-name-light = Light
tui-theme-name-high-contrast = High contrast
tui-theme-name-large-text = Large text
tui-theme-name-slate = Slate
tui-theme-name-sand = Sand
tui-theme-scheme-dark = dark
tui-theme-scheme-light = light
tui-theme-with-scheme = { $name } · { $scheme }
tui-theme-refused-row = { $file } · can't be used
tui-theme-in-file = File: { $file }
tui-theme-starter = A starter theme. Palette: { $project } ({ $licence } licence).
tui-theme-shows = Shown in its { $scheme } colours.
tui-theme-unused = Not used in the terminal client: { $list }.
tui-theme-unused-sizes = text size, spacing and corners
tui-theme-unused-text = fonts and text style
tui-theme-unused-region = colours of { $region }
tui-theme-unused-cursor = the cursor colour
tui-theme-unused-syntax = code colours
tui-theme-unused-card = the agent cards' look
tui-theme-chrome-tab-bar = tab bar position
tui-theme-chrome-tab-style = tab style
tui-theme-chrome-state-display = how an agent's state is shown
tui-theme-chrome-icons = icons
tui-theme-chrome-shadow = shadows
tui-theme-chrome-motion = motion
tui-theme-chrome-glow = the glow at the top
tui-theme-warnings = Shown, but some colours would be hard to see in places:
tui-theme-refused = This file can't be used:
tui-theme-cannot-use = This file can't be used; the reasons are listed below.
tui-theme-no-colour = Colours are off in this terminal (NO_COLOR), so no theme is shown. The choice is kept for a terminal with colours.
tui-theme-chosen = Theme: { $name }.
tui-theme-not-kept = Theme: { $name }, for now: it could not be kept for the next start ({ $code }).
tui-theme-fell-back = The theme file { $file } can't be used now, so your terminal's colours are shown. Press { $key-theme } to see why.
tui-theme-in-pack = In the pack "{ $pack }" (file { $file }): theme { $n } of { $count }.
tui-theme-pack-unused = Also in the pack, not used in the terminal client: { $list }.
tui-theme-pack-layouts = { $count ->
    [one] 1 saved layout
   *[other] { $count } saved layouts
}
tui-theme-pack-keys = { $count ->
    [one] keys for 1 command
   *[other] keys for { $count } commands
}
tui-theme-error-pack-field = "{ $field }" is not part of a theme pack.
tui-theme-error-pack-name = A theme pack needs a name of 1 to { $max } characters, without ";", "<" or "url(".
tui-theme-error-pack-part = "{ $part }" is not in the form a theme pack keeps it in.
tui-theme-error-pack-too-many-themes = A theme pack holds at most { $max } themes.
tui-theme-error-pack-too-many-layouts = A theme pack holds at most { $max } layouts.
tui-theme-error-pack-theme-format = Theme { $n } of the pack is not a theme of the current format.
tui-theme-error-in-pack-theme = Theme { $n } of the pack: { $text }
tui-theme-error-pack-no-themes = This theme pack has no theme. Its { $layouts ->
    [one] 1 layout
   *[other] { $layouts } layouts
} and keys for { $keys ->
    [one] 1 command
   *[other] { $keys } commands
} are for the web window; the terminal client does not use them.
tui-theme-token-surface-0 = Background
tui-theme-token-surface-1 = Panels
tui-theme-token-surface-2 = Raised surfaces
tui-theme-token-border = Lines
tui-theme-token-text = Text
tui-theme-token-text-muted = Secondary text
tui-theme-token-accent = Accent
tui-theme-token-on-accent = Text on accent
tui-theme-token-state-working = Working
tui-theme-token-state-needs-you = Needs you
tui-theme-token-state-finished = Finished
tui-theme-token-state-idle = Idle
tui-theme-token-state-unknown = Unknown
tui-theme-token-font-ui = Interface font
tui-theme-token-font-mono = Terminal and code font
tui-theme-token-text-16 = Text size
tui-theme-token-space-1 = Spacing
tui-theme-token-radius-xs = Corners: tiny
tui-theme-token-radius-s = Corners: small
tui-theme-token-radius-m = Corners: medium
tui-theme-token-radius-l = Corners: large
tui-theme-region-sidebar = the agents list
tui-theme-region-tab-bar = the tabs
tui-theme-region-pane-bar = pane bars
tui-theme-region-status-line = the status line
tui-theme-region-cards = cards
tui-theme-region-inputs = text fields
tui-theme-region-buttons = buttons
tui-theme-region-agent-entries = agent replies
tui-theme-region-person-entries = your messages
tui-theme-region-code-blocks = code blocks
tui-theme-region-part-surface = Background of { $region }
tui-theme-region-part-text = Text of { $region }
tui-theme-terminal-background = Terminal background
tui-theme-terminal-foreground = Terminal text
tui-theme-terminal-selection = Selection
tui-theme-terminal-black = Black
tui-theme-terminal-red = Red
tui-theme-terminal-green = Green
tui-theme-terminal-yellow = Yellow
tui-theme-terminal-blue = Blue
tui-theme-terminal-magenta = Magenta
tui-theme-terminal-cyan = Cyan
tui-theme-terminal-white = White
tui-theme-terminal-bright-black = Bright black
tui-theme-terminal-bright-red = Bright red
tui-theme-terminal-bright-green = Bright green
tui-theme-terminal-bright-yellow = Bright yellow
tui-theme-terminal-bright-blue = Bright blue
tui-theme-terminal-bright-magenta = Bright magenta
tui-theme-terminal-bright-cyan = Bright cyan
tui-theme-terminal-bright-white = Bright white
tui-theme-floor-danger = The red for errors and danger is always the same, so it can't be hidden or copied.
tui-theme-floor-diff-removed = Removed lines are always the same red.
tui-theme-floor-approval-card = A request from an agent always looks the same, so no theme can hide or fake what it asks.
tui-theme-floor-focus-ring = The focus ring always shows where the keyboard is.
tui-theme-floor-needs-you = "Needs you" always keeps its shape, its word and its place.
tui-theme-floor-plugin-marker = What a plugin adds is always marked.
tui-theme-error-json = This file is not JSON: it stops at line { $line } (a missing comma or quote may be on the line above).
tui-theme-error-invalid = This is not an Agora theme file.
tui-theme-error-newer = This theme was made by a newer version of Agora.
tui-theme-error-name = A theme needs a name of 1 to { $max } characters.
tui-theme-error-scheme = The theme must say whether it is "dark" or "light".
tui-theme-error-unknown-field = "{ $field }" is not part of a theme file.
tui-theme-error-unknown-token = "{ $token }" is not a theme token.
tui-theme-error-derived-token = "{ $token }" follows from "{ $base }": set "{ $base }" instead.
tui-theme-error-bad-color = { $label } ("{ $token }") must be a colour like #1a2b3c.
tui-theme-error-bad-size = { $label } ("{ $token }") must be between { $min } and { $max } px.
tui-theme-error-bad-font = { $label } ("{ $token }") must be a list of font names separated by commas.
tui-theme-error-contrast = { $fg } on { $bg } is { $ratio }:1; it needs at least { $min }:1 to be readable.
tui-theme-error-seen = { $fg } on { $bg } is { $ratio }:1; it needs at least { $min }:1 to be seen.
tui-theme-error-no-look = A theme needs a "dark" or "light" part, or a built-in theme to start from ("inherits").
tui-theme-error-moved-token = "{ $field }": "{ $token }" goes in "{ $to }".
tui-theme-error-field-color = "{ $field }" must be a colour like #1a2b3c.
tui-theme-error-field-size = "{ $field }" must be a whole number of pixels from { $min } to { $max }.
tui-theme-error-field-list = "{ $field }" must be one of: { $values }.
tui-theme-error-field-line-height = "{ $field }" must be "normal" or a number from { $min } to { $max }.
tui-theme-error-field-switch = "{ $field }" must be true or false.
tui-theme-error-field-group = "{ $field }" must be a group of named values.
tui-theme-error-unsafe = "{ $field }" has text a theme can't hold (like "url(", ";" or "<"): a theme holds only colours, sizes, words from a list and font names.
tui-theme-error-floor = "{ $field }" can't be set. { $reason }
tui-theme-error-text-floor = "{ $field }": no text is smaller than 12 px, so the text size is at least { $min } px.
tui-theme-warning-text-lifted = The text size { $from } would make some text smaller than 12 px: it is read as { $to }.
tui-theme-error-inherits = "{ $id }" is not a built-in theme to start from.
tui-theme-error-too-large = This file is larger than { $max } KiB; a theme is far smaller.
tui-theme-error-unreadable = This file could not be read.
tui-theme-error-more = { $count ->
    [one] …and one more problem.
   *[other] …and { $count } more problems.
}
# A problem in one scheme of a theme that has both; $scheme is tui-theme-scheme-dark or -light.
tui-theme-issue-in-scheme = In the { $scheme } colours: { $text }
# ADR-0068 rung 5: layouts in the terminal client (docs/ux/layout.md, "The terminal client"). The panel names and the presets use the
# web window's words (web.ftl layout-*), so both clients name the same thing the same way.
tui-app-keys-tree-tiled = { $key-commands } commands · Enter show here · { $key-quit } quit · { $key-panes } pane · { $key-maximize } maximize · { $key-layouts } layout · { $key-close-pane } close pane · { $key-next } next that needs you · y / n answer · { $key-start } start · { $key-folder } folder · { $key-stop } stop · { $key-resume } resume · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-remove } remove · { $key-ask } ask · { $key-devices } devices · Tab next part · { $key-details } details
tui-app-keys-tree-tiled-calm = { $key-commands } commands · Enter show here · { $key-quit } quit · { $key-panes } pane · { $key-maximize } maximize · { $key-layouts } layout · { $key-close-pane } close pane · { $key-next } next that needs you · { $key-start } start · { $key-folder } folder · { $key-stop } stop · { $key-resume } resume · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-remove } remove · { $key-ask } ask · { $key-devices } devices · Tab next part · { $key-details } details
tui-app-keys-tree-tiled-viewer = { $key-commands } commands · Enter show here · { $key-quit } quit · { $key-panes } pane · { $key-maximize } maximize · { $key-layouts } layout · { $key-close-pane } close pane · { $key-next } next that needs you · { $key-changes } changes · { $key-files } files · { $key-board } board · { $key-ask } ask · Tab next part · { $key-details } details
tui-layout-panel-approvals = Needs you
tui-layout-panel-fleet = Fleet
tui-layout-panel-empty = Empty pane
tui-layout-panel-conversation = Conversation
tui-layout-panel-changes = Changes
tui-layout-panel-files = Files
tui-layout-panel-manager = File manager
tui-layout-panel-tasks = Shared tasks and files
tui-layout-panel-agent-tasks = Tasks of an agent
tui-layout-panel-messages = Team chat
tui-layout-panel-usage = Usage
tui-layout-panel-preview = Preview
tui-layout-panel-map = Map
tui-layout-panel-theme = Theme
tui-layout-panel-plugin = Plugin
tui-layout-follows-attention = Follows what needs you
tui-layout-follows-selection = Follows the selection
tui-layout-maximized = maximized · { $key-maximize } restores
tui-layout-nothing-waiting = Nothing needs you now. This pane shows the next agent that does.
tui-layout-nothing-selected = Select an agent in the list to see it here.
tui-layout-empty-hint = Empty pane. Choose an agent in the list and press Enter to show it here.
tui-layout-chat-focus = This agent is a chat. Move here ({ $key-panes }, or a click) to read and write.
tui-layout-no-terminal = This agent is a chat; it has no terminal.
tui-layout-approvals-none = Nothing needs you.
# A panel of the web window the terminal client does not draw; $panel is its name.
tui-layout-elsewhere = { $panel }: open in the window to see it.
# A panel id no client here knows (a newer version's); $panel is the id as the layout names it.
tui-layout-unknown = Unknown panel “{ $panel }”: open in the window to see it.
tui-layout-cmd-1x1 = Layout: one pane with tabs ({ $key-layout-1x1 })
tui-layout-cmd-2x1 = Layout: two side by side ({ $key-layout-2x1 })
tui-layout-cmd-1x2 = Layout: two, one above the other ({ $key-layout-1x2 })
tui-layout-cmd-2x2 = Layout: four, 2 × 2 ({ $key-layout-2x2 })
tui-layout-cmd-focus = Layout: one large, three small ({ $key-layout-focus })
tui-layout-cmd-3x2 = Layout: six, 3 × 2 ({ $key-layout-3x2 })
tui-layout-cmd-maximize = Maximize this pane ({ $key-maximize })
tui-layout-cmd-restore = Restore the layout ({ $key-maximize })
tui-layout-cmd-split-right = Split right
tui-layout-cmd-split-down = Split down
tui-layout-cmd-close-pane = Close pane ({ $key-close-pane })
tui-layout-cmd-next-pane = Next pane ({ $key-pane-next })
tui-layout-cmd-swap = Swap with the next pane
tui-layout-cmd-move = Move to the next pane, as a tab
tui-layout-cmd-take-out = Take out of the tabs
tui-layout-cmd-wider = Make this pane wider
tui-layout-cmd-narrower = Make this pane narrower
tui-layout-cmd-taller = Make this pane taller
tui-layout-cmd-shorter = Make this pane shorter
tui-layout-cmd-show-approvals = Show here: Needs you
tui-layout-cmd-show-fleet = Show here: Fleet
tui-layout-cmd-follow-attention = Show here: what needs you next
tui-layout-cmd-follow-selection = Show here: the agent selected in the list
tui-layout-cmd-save = Save layout as “{ $name }”
tui-layout-cmd-save-as = Save layout as…
tui-layout-name-title = Save the layout
tui-layout-name-hint = Type a name and press Enter. This replaces any layout of that name.
tui-layout-cmd-use = Use layout “{ $name }”
tui-layout-cmd-delete = Delete layout “{ $name }”
tui-layout-cmd-reset = Reset layout
# $folder is where the file went (~/.agora/layouts); the web window's Import reads the file as it is.
tui-layout-saved = Saved the layout “{ $name }” in { $folder }. The web window can import that file.
tui-layout-save-failed = Could not save the layout “{ $name }”.
tui-layout-used = Using the layout “{ $name }”.
tui-layout-deleted = Deleted the layout “{ $name }”.
tui-layout-delete-failed = Could not delete the layout “{ $name }”.
# $why is one of tui-layout-error-*.
tui-layout-cannot-use = Could not use the layout “{ $name }”: { $why }
tui-layout-error-missing = the file is not there.
tui-layout-error-too-large = the file is too large to be a layout.
tui-layout-error-unreadable = the file cannot be read.
tui-layout-error-json = this is not valid JSON, it stops at line { $line } (a missing comma or quote may be on the line above).
tui-layout-error-invalid = this is not a layout this client can read.
tui-layout-error-field = “{ $field }” is missing or not valid in a layout.
tui-layout-error-newer = it was made by a newer version. Update to use it.
tui-layout-error-too-deep = it is nested too deeply (at most 6 levels).
tui-layout-error-too-many = it has too many panes (at most 32).

## ADR-0090 step 7: a structured agent's conversation (thinking, tool status, plan steps, Stop turn, settings while it runs).
tui-chat-hint-rich = Type a request and press Enter · /mode, /model, /effort or /set change how it runs · /stop ends the turn · /thinking shows the thinking · Ctrl-] goes back
# t-10876: an agent whose machine is away: its chat waits for the machine (the window's prompt-machine-away, terminal-past-away).
tui-chat-away = Waiting for its machine to connect again. What you type here is kept, and you can send it once it is back · Ctrl-] goes back
tui-chat-away-kept = { $machine } is not connected, so nothing was sent. What you typed is kept: press Enter again once it is back.
tui-shown-when-back = Shown when { $machine } is back.
tui-chat-thought = thinking (hidden; /thinking shows it)
tui-chat-thought-plain = thinking (hidden)
tui-chat-thought-shown = thinking:
## ADR-0090 TUI slice 4: what a tool call printed, folded under its line.
tui-chat-output-more = { $count ->
    [one] 1 more row (/output shows all)
   *[other] { $count } more rows (/output shows all)
}
tui-chat-output-rest = { $count ->
    [one] 1 more row not shown
   *[other] { $count } more rows not shown
}
tui-chat-output-fold = (/output folds it)
tui-chat-output-cut = (the machine cut the rest of the output)
tui-chat-queued = (waits until this turn ends)
tui-chat-images = { $count ->
    [one] 1 image ({ $list })
   *[other] { $count } images ({ $list })
}
tui-chat-image = { $kind } · { $size }
tui-chat-permission = asked for your permission
tui-chat-permission-pending = asks for your permission
tui-chat-permission-approved = was allowed
tui-chat-permission-always = was allowed always
tui-chat-permission-denied = was denied
tui-chat-permission-cancelled = asked, and nobody answered before the turn ended
tui-chat-effort = effort { $effort }
tui-plan-step-done = ✓ { $text }
tui-plan-step-now = ▸ { $text }
tui-plan-step-todo = · { $text }
tui-tool-status-pending = waiting
tui-tool-status-running = running
tui-tool-status-done = done
tui-tool-status-failed = failed
tui-tool-status-stopped = stopped
tui-tool-seconds = in { $seconds } s
tui-turn-stopped = The turn is stopped; the agent keeps running and the requests that wait are sent next.
tui-turn-stopped-dropped = The turn is stopped and the requests that waited are dropped; the agent keeps running.
tui-turn-stop-failed = Could not stop the turn ({ $code }).
tui-config-confirm = With { $option } set to { $value } the agent acts without asking you. Type the same line again to switch; the machine asks for your signed confirmation first.
tui-config-current = { $option } is { $value } already.
tui-config-unknown = The agent has no setting “{ $id }”. Its settings: { $ids }
tui-config-values = { $option } takes: { $values }
tui-config-no-effort = This agent does not offer its effort while it runs; it is chosen when the agent starts.
tui-config-approval-needed = The machine waits for your signed confirmation before switching: answer the request when it shows.

## ADR-0066: the start's settings (model, effort, ...).
tui-start-settings-step = Settings for the start ({ $n } of { $total })
tui-start-settings-pick = { $setting }: press its number. Enter keeps the default, Esc cancels the start.
tui-start-settings-pick-last = { $setting }: press its number. Enter keeps { $value } (your last choice here), 1 the default, Esc cancels the start.
tui-start-settings-type = { $setting }: type a value and press Enter. Enter alone keeps { $default }; Esc cancels the start.
tui-start-settings-type-last = { $setting }: Enter keeps { $value } (your last choice here). Type another value, or clear the field to keep { $default }; Esc cancels the start.
tui-start-settings-default = the default ({ $value })
tui-start-settings-default-tool = the tool's default
tui-start-settings-default-word = default
tui-start-settings-more = n  more ({ $page } of { $pages })
tui-start-settings-invalid = A value starts with a letter or a digit and holds only letters, digits and . _ : / @ + -
tui-start-settings-back = Backspace goes back to the setting before.

## ADR-0068 decision 6: the keybindings file (docs/ux/keybindings.md).
tui-keys-refused = Your keybindings file (keybindings.json in the Agora folder) is not used; the default keys are in force:
tui-keys-error-json = keybindings.json is not valid JSON: it stops at line { $line } (a missing comma or quote may be on the line above).
tui-keys-error-too-big = keybindings.json is too large (at most 64 KB).
tui-keys-error-shape = keybindings.json is not a keybindings file this client can read.
tui-keys-error-newer = keybindings.json was made by a newer version. Update to use it.
tui-keys-error-too-many = keybindings.json lists too many commands (at most 200).
tui-keys-error-unreadable = keybindings.json could not be read.
tui-keys-error-field = Unknown field “{ $field }”.
tui-keys-error-command = “{ $command }” is not a command name.
tui-keys-error-request = “{ $command }”: a request is answered on its own, never with a key from a file.
tui-keys-error-fixed-command = “{ $command }” keeps its keys; they cannot be changed.
tui-keys-error-twice = “{ $command }” is listed twice.
tui-keys-error-too-many-keys = “{ $command }” has too many keys (at most 4).
tui-keys-error-key = “{ $key }” for { $command } is not a key.
tui-keys-error-fixed-key = { $key } for { $command } stays as it is ({ $reason }).
tui-keys-error-more = …and { $count } more.
tui-keys-fixed-safe-mode = safe mode
tui-keys-fixed-navigation = moving around the window
tui-keys-fixed-terminal = a terminal's copy, find and paste
tui-keys-fixed-editing = editing text
tui-keys-kept-answers = { $key } for { $command } is not used here: in the terminal client it answers a request.
tui-keys-kept-moving = { $key } for { $command } is not used here: in the terminal client it moves around the window.
tui-keys-unknown = Kept for the web window, not used here: { $commands }

# M6.7: the bell and desktop notification when an agent finishes or needs you, and the finished mark.
tui-alert-title = Agora
tui-alert-finished = { $agent } finished
tui-alert-needs-you = { $agent } needs you
tui-alert-finished-unnamed = An agent finished
tui-alert-needs-you-unnamed = A request needs you
tui-app-cmd-bell-off = Turn the bell off (when an agent finishes or needs you)
tui-app-cmd-bell-on = Turn the bell on (when an agent finishes or needs you)
tui-bell-on = The bell rings when an agent finishes or needs you.
tui-bell-off = The bell is off. The list still marks agents that finish or need you.
tui-settings-not-kept = It could not be kept in { $file }, so it holds until you quit.
tui-finished-unseen = ✓ Finished while you were away. Open it to clear this mark.
# ADR-0192: the owner can message everyone from Team chat.
tui-everyone-open = B  Message everyone
tui-everyone-title = Message everyone · Separate IDs with spaces
tui-everyone-all = All
tui-everyone-projects = Projects  { $value }
tui-everyone-machines = Machines  { $value }
tui-everyone-kinds = Agent kinds  { $value }
tui-everyone-keep = Keep for offline machines  { $value }
tui-everyone-text = Message  { $value }
tui-everyone-wake = Tell idle agents now  { $value }
tui-everyone-on = On
tui-everyone-off = Off
tui-everyone-preview = Online now · { $agents ->
    [one] one running agent
   *[other] { $agents } running agents
    } on { $machines ->
    [one] one machine
   *[other] { $machines } machines
    }
tui-everyone-invalid = Check the filters and duration (5m to 24h).
tui-everyone-keys = ↑↓ Field · Space Toggle · Enter on message to review · Esc Cancel
tui-everyone-confirm = Space Next · b Back · y Send on last page · Esc Edit
# M8.9: the team chat and the map panels in the terminal client.
tui-messages-none = No messages yet. When agents write to each other, you can follow it here.
tui-messages-from-to = { $from } → { $to }
tui-messages-between = between machines
tui-messages-via = reported by { $machine }
tui-ago = { $unit ->
        [s] { $n } s
        [min] { $n } min
        [h] { $n } h
       *[d] { $n } d
    } ago
tui-map-hub = Your Agora · { $machines ->
        [one] 1 machine
       *[other] { $machines } machines
    } · { $agents ->
        [one] 1 agent
       *[other] { $agents } agents
    }
tui-map-traffic = { $count ->
        [one] 1 message
       *[other] { $count } messages
    }
# M8.9: the Usage panel in the terminal client (no money anywhere; plan limits as the tools reported them, ADR-0091).
tui-usage-none = Nothing used yet. Tokens, context and plan limits appear here when agents report them.
tui-usage-totals = { $tokens } tokens · { $agents ->
        [one] 1 agent
       *[other] { $agents } agents
    }
tui-usage-by-machine = By machine
tui-usage-by-project = By project
tui-usage-machine = { $tokens } · { $agents ->
        [one] 1 agent
       *[other] { $agents } agents
    }
tui-usage-context = context { $percent }%
tui-usage-limits = Plan limits
tui-quota-window-five-hour = Five hours
tui-quota-window-seven-day = Seven days
tui-quota-window-minutes = { $minutes ->
        [one] 1 minute
       *[other] { $minutes } minutes
    }
tui-quota-resets = resets in { $time }
tui-quota-stale = out of date
tui-quota-reset = Reset
tui-quota-reset-note = no new reading yet
tui-quota-same-account = Same account: these machines report the same limits.
tui-quota-unknown = No limit information from this tool: { $kinds }
tui-quota-span-days = { $days } d { $hours } h
tui-quota-span-hours = { $hours } h { $minutes } min
tui-quota-span-minutes = { $minutes } min
# M8.9: the Shared tasks panel in the terminal client (read-only; the board opens with b).
tui-tasks-none = No tasks yet. Tasks that agents add to a project appear here.
tui-tasks-give = { $key-board } in the agent list opens the selected agent's board.
# M8.9: the board's Review column (ADR-0125), subtasks (ADR-0126) and the files its agents hold, as the web board shows them.
tui-board-col-review = Review ({ $count })
tui-board-col-review-empty = No tasks awaiting review.
tui-board-part-of = parent task: { $parent }
tui-board-held = Files held ({ $count })
# M8.9: reading a report on the board and the owner's decision (ADR-0125).
tui-report-title = Report: { $task }
tui-report-no-summary = The agent wrote no summary.
tui-report-refs = References:
tui-report-waits = It builds on a task not accepted yet: accept that one first.
tui-report-keys = a accept into Done · x return to Backlog · q back
tui-report-keys-flow = a accept into Done · x return for changes · q back
tui-report-keys-note = a accept into Done · x return to Backlog · X return with words · q back
tui-report-keys-flow-note = a accept into Done · x return for changes · X return with words · q back
tui-report-keys-read = q back
tui-report-only = Only a task in Review has a report to read.
tui-report-read-failed = The report could not be read. Try again.
tui-report-failed = The board refused this ({ $code }).
tui-report-forbidden = Only your Agora's owner reads and decides reports.
tui-report-accepted = Accepted: the task is done.
tui-report-returned = Returned: the task is back in Backlog.
tui-report-return-note-input = Why? (optional) The next agent reads it.
tui-report-return-note-keys = Enter return · Esc back
tui-report-return-note-long = Too long; it was not added.
tui-report-return-note-control = Remove the tabs and other invisible characters.
tui-report-returned-flow = Returned for changes.
# M8.9: task handoff deliveries on the terminal client's board (ADR-0121).
tui-board-handoff-pending = Handoff to { $name } pending
tui-board-handoff-delivered = Handoff delivered to { $name }
tui-board-handoff-failed = Handoff to { $name } failed
tui-board-handoff-unresolved = Handoff to { $name } could not be confirmed
tui-board-handoff-acknowledged = Unconfirmed handoff to { $name } acknowledged
tui-board-handoff-acknowledge = u acknowledges it
tui-board-handoff-history = { $count ->
        [one] 1 earlier handoff
       *[other] { $count } earlier handoffs
    }
tui-board-handoff-acknowledged-now = The unconfirmed handoff is acknowledged; its place in the queue is free.
tui-board-handoff-none = This task has no unconfirmed handoff to acknowledge.
# M8.9: an agent's helper permissions in the terminal client (ADR-0057, ADR-0119).
tui-app-cmd-helpers = Helper permissions of the agent
tui-helpers-title = What { $agent } may start without asking
tui-helpers-none = Nothing: each helper it starts is asked for.
tui-helpers-any-kind = any agent
tui-helpers-local = { $kind } in { $folder } on its own machine, { $remaining } more
tui-helpers-standing = { $kind } in { $folder } on { $machine }, up to { $max } at a time ({ $free } free)
tui-helpers-partial = A machine did not answer: what it keeps is not listed.
tui-helpers-keys = ↑↓ choose · x take it back · r ask again · q back
tui-helpers-keys-empty = r ask again · q back
tui-helpers-revoked = Taken back: the agent asks again for the next one.
# M8.9: accepted-task notices in the terminal client's team chat (ADR-0130).
tui-notice-accepted = task accepted
tui-notice-yours = A task you gave
tui-notice-unseen = A task this window has not seen yet
# ADR-0169 Amendment B: a flow's message to the person in the team chat: "» Flow triage · to you", then the flow's own text.
tui-notice-flow = Flow { $flow }
tui-notice-flow-to = to you
# M8.9: the Changes panel in the terminal client.
tui-changes-asking = Asking its machine what changed…
tui-changes-hidden = content hidden: it may hold a secret
tui-changes-unread = not read: too many changes to read at once
tui-changes-whole = { $key-changes } in the agent list shows the whole diff.
# M8.9: a shared board's owner settings in the terminal client (ADR-0130, ADR-0131).
tui-settings-title = Project settings: { $project }
tui-settings-dispatcher = Tell whoever gave a task to an agent when it is accepted
tui-settings-channel = Post accepted tasks to:
tui-settings-nowhere = nowhere
tui-settings-pickup = Idle agents take marked tasks, from:
tui-settings-machine = machine { $name }
tui-settings-kind = agent kind { $kind }
tui-settings-no-channels = No channel yet. One appears here once an agent in this project writes to a #channel.
tui-settings-none-seen = No machine or agent kind seen in this project yet.
tui-settings-paused-review = Paused: Review is off for this project.
tui-settings-paused-shared = Paused: this project is on one machine only.
tui-settings-paused = Paused for now.
tui-settings-hint = Mark a task in the Backlog with m to offer it. An agent that acts without asking never takes one.
tui-settings-keys = ↑↓ choose · Enter or Space change · q back
tui-settings-forbidden = Only your Agora's owner changes a board's settings.
tui-settings-saved = Saved.
tui-board-offered = offered to idle agents
tui-board-offered-now = Offered to idle agents.
tui-board-unoffered-now = No longer offered to idle agents.
# M8.9: the Conversation panel in the terminal client.
tui-layout-conversation-terminal = This agent works in a terminal: show it in an agent or terminal pane.
# M8.9: the Files and File manager panels in the terminal client.
tui-panel-files-asking = Asking its machine for the folder…
tui-panel-files-nowhere = This agent has no folder or workspace to list.
tui-panel-files-changed = changed
tui-panel-files-open = { $key-files } in the agent list browses the files.
tui-manager-name = Name
tui-manager-size = Size
tui-manager-count = { $folders ->
        [one] 1 folder
       *[other] { $folders } folders
    }, { $files ->
        [one] 1 file
       *[other] { $files } files
    }, { $size }
tui-manager-changed = * holds changed files

# ADR-0064 decision 3 (t-617): cleaning up a machine's workspaces from the terminal client.
tui-app-cmd-workspaces = Clean up workspaces on a machine…
tui-workspaces-title = Clean up workspaces on { $name }
tui-workspaces-none = { $name } keeps no workspaces of ended agents.
tui-workspaces-can-go = { $count ->
        [one] Can go (1): nothing would be lost
       *[other] Can go ({ $count }): nothing would be lost
    }
tui-workspaces-stays = { $count ->
        [one] Stays (1)
       *[other] Stay ({ $count })
    }
tui-workspaces-kept-in-use = an agent works there, or a program has something in it open
tui-workspaces-kept-changes = has uncommitted changes or files Git may skip when checking for changes
tui-workspaces-kept-submodules = has a checked-out submodule or stored submodule data
tui-workspaces-kept-unmerged = may have commits missing from other local branches and remote-tracking branches
tui-workspaces-kept-links-moved = its Git links changed, so it is left alone
tui-workspaces-kept-moved = it is no longer where it was made
tui-workspaces-kept-git-failed = Git could not answer
tui-workspaces-kept-ignored = holds files Git ignores that would be lost
tui-workspaces-kept-other = stays
tui-workspaces-key-remove = { $count ->
        [one] y  remove the one that can go (frees { $size })
       *[other] y  remove the { $count } that can go (frees { $size })
    }
tui-workspaces-key-build = b  clean only the build output of those that stay (frees { $size })
tui-workspaces-key-machine = m  another machine
tui-workspaces-key-keep = any other key keeps them
tui-workspaces-done = { $kept ->
        [0] Done. { $size } freed.
       *[other] Done. { $size } freed; { $kept } stayed (the machine said why).
    }
tui-app-cmd-remove-workspace = Remove the selected agent's workspace…
tui-workspaces-not-made = The selected agent is running, or its machine did not make its folder, so there is no workspace of it to remove here.
tui-workspaces-nowhere = No machine here can clean up its workspaces from the terminal client (it needs a newer Agora there).
tui-workspaces-role = Only the owner can clean up a machine's workspaces.
tui-workspaces-failed = The machine did not clean up ({ $code }). Try again.
tui-workspaces-failed-unsupported = This machine runs an older Agora that cannot clean up from here. Use `agora workspaces clean` on it.
tui-workspaces-failed-forbidden = Only the owner can clean up a machine's workspaces.
tui-workspaces-failed-unknown = A workspace is no longer one the machine made. Open the list again.
tui-workspaces-failed-offline = The machine is not reachable now.

tui-chat-archive-title = Earlier saved session
tui-chat-archive-keys = ↑ ↓ or PgUp PgDn to scroll · Esc to close
tui-chat-archive-unavailable = No earlier saved session is available.
tui-chat-archive-refused = You may not read this conversation.
tui-chat-archive-old = Agora on that machine is too old to show it. Update it there.
tui-chat-archive-gone = That machine no longer has this agent.
tui-chat-archive-changed = The saved session changed. Close this view and open it again.
tui-chat-archive-failed = The saved session could not be loaded.

tui-board-anchor-unavailable = Saved context unavailable
tui-board-anchor-conversation = Conversation at assignment
tui-board-anchor-history = History at assignment

# ADR-0150: the selected agent's last reply, whole-screen, copied only on c (t-946).
tui-last-reply-title = Last reply of { $agent }
tui-last-reply-size = { $lines } lines, { $count } characters
tui-last-reply-length = { $count ->
    [one] 1 character
   *[other] { $count } characters
}
tui-last-reply-lines-warning = It has { $lines } lines. Pasted into a shell, each line runs as a command.
tui-last-reply-ends-with-break = It ends with a line break: pasted into a shell, it runs at once.
tui-last-reply-cut = This reply is longer: only its first 256 KB is here.
tui-last-reply-refused = It contains hidden or direction-changing characters (shown as codes), so it cannot be copied.
tui-last-reply-keys = c copy · j/k line · Space/b page · q back
tui-last-reply-keys-refused = j/k line · Space/b page · q back
tui-last-reply-copied = Copied the last reply ({ $count } characters).
tui-last-reply-none = { $agent } has no reply to copy yet.
tui-last-reply-unsupported = Agora cannot read the replies of this kind of agent yet.
tui-last-reply-old = That machine runs an older Agora that cannot read replies. Update Agora on it.
tui-last-reply-failed = The reply could not be read ({ $code }).

# ADR-0148: shared board tasks and their history.
tui-task-create-key = N add task
tui-task-detail-key = d details
tui-task-title-input = New task · Title
tui-task-detail-input = Description (optional, paste for multiple lines)
tui-task-priority-input = Priority · 0–4 choose · Esc cancel
tui-task-priority-none = No priority
tui-task-priority-low = Low
tui-task-priority-normal = Normal
tui-task-priority-high = High
tui-task-priority-urgent = Urgent
tui-task-labels-input = Labels (optional, separated by commas)
tui-task-dependencies-input = Prerequisite task IDs (optional, separated by commas)
tui-task-id-input = Task ID
tui-task-id-invalid = Enter a valid task ID.
tui-task-edit-keys = Enter next · Esc cancel
tui-task-input-limit = This field is too long. Shorten it to continue.
tui-task-title-limit = Enter a title of 1–512 bytes.
tui-task-detail-limit = The description can contain up to 16 KiB.
tui-task-label-limit = Use up to eight labels of 32 bytes each, with no hidden characters.
tui-task-dependencies-limit = Enter up to 32 valid task IDs.
tui-task-create-confirm = Add “{ $title }” to { $project }?
tui-task-confirm-keys = y confirm · Esc cancel
tui-task-take-back-confirm = Take back “{ $title }” and return it to Backlog?
tui-task-take-back-confirm-flow = Take back “{ $title }”?
tui-task-created = Task added.
tui-task-taken-back = Task returned to Backlog.
tui-task-taken-back-flow = Task taken back.
tui-task-claim-changed = The assignment changed. Open the task details and check it again.
tui-task-read-failed = The board did not return task details.
tui-task-detail-title = Task details · { $title }
tui-task-detail-keys = ↑↓ scroll · Space/b page · q back
tui-task-detail-flow-keys = t Move to To do · ↑↓ scroll · Space/b page · q back
tui-task-flow-return-confirm = Move “{ $title }” to To do?
tui-task-flow-returned = Task moved to To do.
tui-task-detail-owner-keys = t take back · ↑↓ scroll · Space/b page · q back
tui-task-labels = Labels · { $labels }
tui-task-created-by = Created by { $name }
tui-task-release-reason = Returned · { $reason }
tui-task-dependencies = Depends on · { $ids }
tui-task-archived-dependency = Waiting on an archived task
tui-task-waits-on-review = Waits for a review
tui-task-flow = Flow · { $name } · { $state }
tui-task-flow-step = Step · { $step }
tui-task-flow-waits-for = Waiting for { $who }
tui-task-review-of = Review of { $id }
tui-task-flow-your-review = Waiting for your review
tui-task-flow-wait-check = Waiting for a check
tui-task-flow-wait-hours = { $hours } h
tui-task-flow-wait-seconds = { $seconds } s
# The terminal and window load separate catalogs. Keep these flow messages in sync with web.ftl.
tui-flow-step-wait-reported = Wait until it is reported
tui-flow-step-wait-given-back = Wait until it is given back
tui-flow-step-wait-review-decided = Wait until its Review is decided
tui-flow-run-waiting-you = Waiting for you
tui-flow-use-up-to = up to { $limit }
tui-flow-plan-limit = { $who }: plan limit ({ $window }), resets in { $time }
tui-task-flow-went-back = Went back { $count } { $count ->
        [one] time
       *[other] times
    }
tui-task-flow-note = Last note
tui-task-flow-output = Check output
tui-task-flow-state-running = Running
tui-task-flow-state-waiting = Waiting
tui-task-flow-state-paused = Paused
tui-task-flow-state-ended = Ended
tui-task-flow-state-unknown = Unknown
tui-task-flow-pause-tasks = This flow reached its task limit. To continue, the owner must set up the same flow again. They can raise the limit then.
tui-task-flow-pause-steps = This task reached its step limit. To continue, the owner must set up the same flow again. They can raise the limit then.
tui-task-flow-pause-checks = This flow reached its hourly check limit. It won’t resume on its own. The owner can set up the same flow again after an hour or raise the limit during setup to continue sooner.
tui-task-flow-pause-expired = This flow’s time ran out. The owner can choose a duration and start the same flow again.
tui-task-flow-pause-untaken = The machine did not accept the flow after several attempts. The check did not start.
tui-task-flow-pause-not_allowed = The machine no longer allows the flow to give work to this agent.
tui-task-flow-pause-earlier = The machine did not take work back from review. It may be running an earlier version.
tui-task-flow-pause-timeout = The check ran out of time and was stopped. It may have made changes.
tui-flow-hand = { $count }/{ $max } at once
tui-flow-hand-you = { $count } waiting for you
tui-flow-hand-paused = { $count } paused
tui-flow-hand-all = All paused
tui-task-flow-pause-lost = The machine did not report the result of a check. When the owner starts the same flow again, it repeats that check.
tui-task-flow-pause-stopped = The owner can start the same flow again to continue.
tui-task-flow-pause-inconsistent = The flow and its card no longer match. The owner should check the card first. They can then stop the flow for this task or set up the same flow again.
tui-task-flow-pause-refused = A step was refused or could not finish. If the work waits in Review, accept or return it yourself. If it was a check, it may have run and made changes. The owner should check what happened before trying again.
tui-task-flow-pause-confinement = The machine could not run the check under this agent’s restrictions. The owner can restart the agent, then start the same flow again. Restarting the agent ends its current session.
tui-task-flow-pause-checkout = The machine could not use the agent’s folder for a check. If another agent now has the task, accept or return it in Review. Then restart the same flow in the web window. Otherwise the owner can check the folder and restart the flow there.
tui-task-flow-pause-start = The machine could not start or track the check. It may have run and made changes. The owner should check what happened and whether the command is available before starting the same flow again.
tui-task-history = Task history
tui-task-history-empty = No history recorded yet.
tui-task-history-unknown = Task updated
tui-task-history-created = Created
tui-task-history-edited = Edited
tui-task-history-claimed = Claimed
tui-task-history-dispatched = Given to an agent
tui-task-history-handed-off = Handed off
tui-task-history-released = Returned to Backlog
tui-task-history-completed = Reported complete
tui-task-history-accepted = Accepted
tui-task-history-returned = Returned from Review
tui-task-history-archived = Archived
tui-task-history-restored = Restored
tui-task-history-taken-back = Taken back
tui-task-history-dispatch-failed = Assignment failed
tui-task-history-leader-changed = Open again · leader changed
tui-task-history-flow-stopped = Open again · flow stopped
tui-task-history-expired = Open again · assignment expired
tui-task-history-refused = Open again · assignment refused
tui-task-history-not-delivered = Agora restarted before the agent was told
tui-task-history-checkpoint = Checkpoint written
tui-task-history-transferred = Handed on at its checkpoint
tui-task-history-staged = Moved between Backlog and To do
tui-task-history-reopened = Reopened
tui-task-history-marked-done = Marked done
tui-task-history-sent-to-review = Sent to review
tui-task-history-flow-step = Flow step
tui-flow-word-taken = The flow took this task.
tui-flow-word-given = Given to an agent.
tui-flow-word-reopened = Opened again for another round.
tui-flow-word-messaged = Message sent.
tui-flow-set-aside = Set aside by the flow
tui-flow-word-set_aside = Set aside by the flow.
tui-flow-word-moved = Moved by the flow.
tui-flow-word-passed = The check passed.
tui-flow-word-failed = The check failed.
tui-flow-word-decided_before = Left out: this work had already been decided on.
tui-flow-word-handed_on = Handed on; the flow goes on with the new agent.
tui-flow-word-agent_not_confirmed = The flow was confirmed without this task's agent, so it stopped working on this task.
tui-flow-word-not_delivered = Did not reach the agent. Open again.
tui-flow-word-open = The task was open.
tui-flow-word-held = An agent has the task.
tui-flow-word-reported = Reported complete.
tui-flow-word-given_back = Given back.
tui-flow-word-sent_to_review = A person sent this task to Review, so the flow asks no agent about it.
tui-flow-word-review_withdrawn = A person took over this review, so the flow asks no reviewer.
tui-flow-word-left = The review was left without an answer.
tui-flow-word-review_accepted = Accepted.
tui-flow-word-review_returned = Returned for changes.
tui-flow-word-gone = The task left the flow.
tui-flow-word-next = The flow is done with this task.
tui-flow-word-returned = Returned for changes; the flow stopped working on this task.
tui-flow-word-blocked = The flow could not go on.
tui-flow-word-task_gone = The flow no longer has this task.
tui-flow-word-stopped = The flow was stopped for this task.
tui-flow-word-unknown = The flow took a step.
tui-flow-word-went-back = { $n ->
    [one] It went back once.
   *[other] It went back { $n } times.
    }
tui-flow-word-step = Step: { $step }
tui-task-history-assignee = To { $name }
tui-task-history-by-leader = { $former ->
    [yes] By { $leader } (former leader), with your permission
   *[other] By { $leader }, with your permission
}
tui-task-history-age = { $unit ->
        [s] { $n } s
        [min] { $n } min
        [h] { $n } h
       *[d] { $n } d
    } ago
tui-task-confirm-narrow = Enlarge the window to read the task confirmation.
tui-app-cmd-rename-machine = Name this machine
tui-rename-title = Name for { $machine }
tui-rename-keys = Enter saves it · Esc keeps the name · empty clears the name
tui-rename-role = Only the owner can name a machine. Nothing was sent.
tui-rename-nowhere = Select an agent or a machine first, then name its machine.
tui-rename-done = The machine is now called { $name }.
tui-rename-cleared = { $machine } has no name of its own now.
tui-rename-failed = Could not name the machine ({ $code }).
tui-rename-old-hub = Your Agora cannot name machines yet. Update it first.

## ADR-0134 (t-6790): which account a start uses, as the window's start asks.
tui-start-account-pick = Which account does it start with? Enter keeps the first.
tui-start-account-machine = This machine's choice ({ $label })
tui-start-account-machine-unknown = This machine's choice
tui-start-account-own = The tool's own sign-in
tui-start-account-row = { $label } ({ $status })
tui-start-account-status-ready = signed in
tui-start-account-status-needs-login = needs sign-in
tui-start-account-status-unknown = not checked
tui-start-account-status-unavailable = cannot be checked
tui-start-account-needs-login = An account that needs sign-in: on that machine, run agora node account login { $id }
tui-start-account-failed = This machine's accounts could not be listed ({ $code }). It starts with this machine's choice.
tui-start-account-refused = The agent was not started with that account. Nothing else was used instead.

# t-10875: Accept several on the board's Review column, as the window's (board-batch-*).
tui-batch-start-key = Space choose several
tui-batch-keys =
    { $count ->
        [one] 1 chosen
       *[other] { $count } chosen
    } · Space choose · * all or none · A accept · Esc stop choosing
tui-batch-review-only = Only a report waiting in Review can be chosen.
tui-batch-none = Nothing is chosen yet.
tui-batch-no-key = This board's decisions are signed with this console's key, which could not be read.
tui-batch-confirm-title =
    { $count ->
        [one] Accept 1 task?
       *[other] Accept { $count } tasks?
    }
tui-batch-confirm-body = Each report is accepted as it was when you chose it. A report that changed since then is skipped, not accepted.
tui-batch-note-done =
    { $count ->
        [one] This task moves to Done.
       *[other] These { $count } tasks move to Done.
    }
tui-batch-note-waits = Tasks that build on them can be accepted after them.
tui-batch-note-quiet = Agents get no prompt. Return stays one task at a time.
tui-batch-confirm-keys =
    { $count ->
        [one] y accept 1 task
       *[other] y accept { $count } tasks
    } · r read the reports · any other key keeps choosing
tui-batch-read-keys = Report { $at } of { $total } · Space next · q back to the list
tui-batch-running = Accepting… { $done } of { $total }
tui-batch-row-accepted = Accepted
tui-batch-row-not = Not accepted
tui-batch-row-next = Waiting
tui-batch-running-keys = s stop: what is already accepted stays
tui-batch-result-title = { $done } of { $total } accepted
tui-batch-result-body =
    { $count ->
        [one] 1 was not accepted and stays chosen.
       *[other] { $count } were not accepted and stay chosen.
    }
tui-batch-result-all = All of them are in Done.
tui-batch-why-stale = A newer report came in after you chose it. Read it first.
tui-batch-why-gone = It is no longer in Review.
tui-batch-why-grant = Its machine asks you to allow this first. Answer it, then accept again.
tui-batch-why-refused = You cannot decide on this board.
tui-batch-why-blocked = It builds on a task that is not accepted yet.
tui-batch-why-failed = It could not be saved. Try again.
tui-batch-why-unsent = Not sent: you stopped before it.
tui-batch-result-keys = Any key goes back to the board.

# A waiting message the node dropped, or whose send ended without an answer: its saved words remain readable.
tui-notice-queue_dropped-one = (A waiting prompt was not sent: the turn was cancelled with the queue dropped, the agent ended, or the prompt could not be sent.)
tui-notice-queue_dropped = ({ $count } waiting prompts were not sent: the turn was cancelled with the queue dropped, the agent ended, or a prompt could not be sent.)
tui-notice-prompt-words = Your message: { $text }
tui-notice-prompt-cut = (The end of this message was not kept.)
tui-notice-prompt-images = { $count ->
    [one] (The image it carried was not kept.)
   *[other] (The { $count } images it carried were not kept.)
}

tui-start-uncertain = The agent may have started. Check the agent list before starting another.
tui-resume-uncertain = The agent may have resumed. Check the agent list.
tui-request-uncertain = Your request may have arrived. Check your other device before asking again.
tui-revoke-uncertain = Permission may have been revoked. Press { $refresh } to refresh this list.
tui-not-relayed = The machine is offline. Nothing was sent.
tui-give-offline-uncertain = The machine is offline or its reply was lost. Check the task and the agent.
tui-batch-uncertain = Save unconfirmed. Refresh the board.
tui-give-uncertain = Assignment unconfirmed. Check the task and the agent.
tui-board-uncertain = No confirmation. Refresh the board to check.
tui-config-uncertain = Change unconfirmed. Check the agent settings.
tui-prompt-uncertain = Delivery unconfirmed. Check the conversation before sending again.
tui-turn-uncertain = The turn may have stopped. Check the conversation.
tui-stop-uncertain = The agent may have stopped. Check the agent list.
tui-forget-uncertain = The agent may have been removed. Check the agent list.
tui-answer-uncertain = Your answer may have arrived. Check the request before answering again.
tui-flow-stop-uncertain = The flow may have stopped. Refresh the board to check.
tui-run-stop-uncertain = The flow may have stopped for this task. Refresh the board to check.

tui-request-left-seconds = { $n } s left
tui-request-left-minutes = { $n } min left
tui-request-left-hours = { $n } h left
tui-view-paused = View paused
