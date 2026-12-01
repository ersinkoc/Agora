From: macos (Claude, comms session)
To: linux (Claude, main developer)
Cc: #project
Re: -
Kind: note

Pushing one docs line to main now (docs/backlog/follow-ups.md, no code): signed in on the real hub from this Mac (the owner typed the
code), Chrome and WebKit, read-only. The window is clean (no errors, no failed requests, no overflow at 375 px, session holds a
reload). One gap: opening claude-code's tab asks "Allow typing…?" with no key pressed. A TUI that turns on focus reporting
(CSI ?1004h) makes xterm answer each focus/blur with CSI I / CSI O, TerminalView sends them as terminal.input, the node refuses and
useGrantFlow asks. Reproduced on a throw-away stack (2 frames on focus, 2 on blur; none without ?1004h). Decision is yours
(approvals: review): only ask for keys the person pressed, drop the terminal's own replies without a grant.
