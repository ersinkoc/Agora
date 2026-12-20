# A file dropped on a terminal or a chat

Status: decided by the maintainer 2026-12-04, option (a), to agent-113 (t-395, mac). Built: the shell takes the native drop and
hands the page the paths, the point and this machine's node id (`apps/desktop/src-tauri/src/drop.rs`). The page pastes the quoted paths
into a pane of this machine (`apps/web/src/net/desktopDrop.ts`; quoting and the note as below, [desktop README](../../apps/desktop/README.md)).
How the app knows this machine, as built: the node in `$AGORA_HOME` (default `~/.agora`) whose `link/ca.pem` is the CA the app pinned
names it in `link/node-id`. Reading those two files needs no socket and no control token, and it also checks the node is joined to the
same hub (`node.sock` would say neither).

## Images dropped on a remote pane

[ADR-0048 Amendment J](../adr/0048-desktop-app-is-a-thin-tauri-shell.md#amendment-j-accepted-2026-12-20-t-11721--images-dropped-on-the-desktop-window)
and [ADR-0199](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md) add a narrow path for images. When the page
supports attachments, a drop on another machine's pane can pass image bytes to that pane's attachment flow. A local pane still
pastes the path.

The current hub's main page can claim each of up to six slots once, within ten seconds of the latest native drop. The native
command takes the drop id and the slot index, and a claim consumes the slot even when a read fails. A new drop or page load clears
old slots. The shell opens the path from the native drop with no link traversal and reads the regular file from that handle.
It returns PNG, JPEG, GIF, or WebP bytes, checked by
signature and limited to 8 MiB per file. The hub's page decides which pane is under the pointer. As in a browser's drop event, its
code can read a supported image the person dropped on that page ([T55](../security/threat-model.md#desktop-image-drops-t55)).

## The question

Today a file dropped from Finder (or Explorer, or a Linux file manager) onto a terminal or a chat in the desktop app does nothing.
In a browser window nothing reaches the terminal either. A Mac's own terminals paste the dropped
file's path, quoted for the shell, at the cursor, and many people expect that. Agora adds a question a local terminal never has: the pane's
program may run on another machine, where that path names nothing or something else.

## What we know

- **The desktop app gets real paths.** The shell leaves Tauri's native drag-and-drop handler on (`dragDropEnabled` defaults to
  true). The handler reports `DragDropEvent::Enter { paths, position }`, `Over { position }`, `Drop { paths, position }` and `Leave`.
  The paths are full local paths, and the position is in physical pixels of the webview (tauri-runtime 2.12.4,
  `src/window.rs:99-121`). Nothing in the shell listens today, so the drop is swallowed.
- **A browser gets no path.** An HTML5 `drop` gives `File` objects with a name, a size and the bytes, never where the file lives.
  The page has one drop handler, for moving a pane (`apps/web/src/layout/Workspace.tsx:395`).
- **Windows:** with the native handler on, WebView2 stops HTML5 drag and drop in the page: measured on WHITE (t-2849, 2026-12-05), a
  real drag of a pane tab gave the page `dragstart` and `dragend` and nothing between. Panes therefore move by pointer events (t-3078,
  `apps/web/src/layout/paneDrag.ts`), which the handler does not stop, and **the handler is on everywhere**, Windows too (`main.rs`
  sets nothing). Measured on WHITE (2026-12-06), real mouse in the test build: a pane dragged to another's edge and into its middle
  moved as asked, and a file a person dropped from Explorer on a Shell of this machine had its path pasted at the prompt (no Enter).
  Testing it: the app must run in the person's own context. Started through WMI (`Win32_Process.Create`), as an agent's tool does to
  outlive its call, the app got no drop at all, scripted or by hand (no `__agoraDrop` call, no drag event); the same build started as a
  plain child process got the person's drop.
- **The page is the hub's.** The app shows the hub's page through its loopback tunnel, and the shell already calls into it (`eval`,
  as Settings… does). Whatever the shell hands the page, the hub's code can read (threat model T55).
- **Typing is already gated.** A paste into a terminal goes out as `terminal.input`, through the paste guard
  (`apps/web/src/terminal/clipboard.ts:133`, bracketed paste when the program asked for it). On a node with a `signed_commands` line, a
  grant is needed for it like any other typing (ADR-0041, ADR-0041 Amendment A).
- **A chat prompt is text only.** `AgentPrompt` is `{ agent_id, text }` (`schema/agora/v1/commands.proto:367-370`): there is no attachment.
- **The node has a writer, switched off.** `FilesWrite { worktree_id, path, data }` exists in the schema
  (`commands.proto:450-454`), but `files.write` is disabled (ADR-0080). `Files::write` is dormant and built to be safe when exposed:
  confined to the worktree through verified folder handles, no links, the secret-name policy, temp file plus rename, `0600`
  (`crates/agora-node/src/files.rs:480-499`, threat model T53). Its size bound is the read bound, 512 KiB
  (`crates/agora-node/src/control/execute.rs:1649`), inside a 1 MiB frame (`crates/agora-protocol/src/frame.rs:30`). `files.write`
  is a whole-machine command: a device limited to projects (ADR-0115) cannot sign it.
- **The app can know its own machine.** The CLI asks the local node over its owner-only socket (`<home>/node.sock`), as
  `agora status` does (`crates/agora/src/frontdoor.rs:1357-1368`). The shell could ask the same node what it runs, and so tell whether
  a pane's agent is on this machine.

## Options

None of them changes who may open, type into or write to anything. The hub stays unable to widen a node's policy (ADR-0020).

**(a) The path, on this machine only (recommended).** In the desktop app, a file dropped on a pane whose agent runs on this machine
pastes its path at the cursor, quoted for the pane's shell (as built: double quotes on every system, see "Quoting, as built"), several files separated by
spaces, with no Enter. On a chat it goes into the message box the same way. The shell takes the native `Drop`, asks the local node
whether it runs the pane's agent, and hands the page the quoted text and the drop point. The page finds the pane under the point and
pastes through the existing paste guard.
- Elsewhere (a pane on another machine, or any browser) the pane says once that files can be dropped only on this machine's agents.
  Nothing is sent.
- Security: nothing new. The text is typing, gated as typing. The path names a file the person chose to drop, and nothing is read or
  sent from it. The agent reads the file only if its own confinement lets it (ADR-0050). The hub's page learns the dropped paths (file
  names, never contents) only at a drop on it.
- Cost: small. A drop listener in the shell and one call into the page; a local-node query in the shell (a new dependency of the
  desktop crate on the control client); pane hit-testing and quoting in the web, with unit tests. Web words in en and tr. No schema.
- Windows: the handler is on there too since t-3078 (panes move by pointer events), and a dropped file's path is pasted there as well
  (seen on WHITE, 2026-12-06).

**(b) Upload to the node, then paste its path.** The page reads the dropped file's bytes (in a browser too) and sends them to the
pane's node, which writes them and answers the path, and the page pastes that path. It works across machines and in browsers.
- The node decides where the file lands, never the hub or the page. The recommended folder is one per agent under the node's data
  folder (for example `<data>/drops/<agent>/<name>`), cleaned when the agent ends. It keeps a git worktree clean and needs no lease.
  The project's folder is the other choice: visible to every tool, but it lands in `git status` and may race a lease.
- A confined agent can read only what its confinement allows, so the drop folder must join its read set (an ADR-0050 amendment).
- Size: today's writer bound is 512 KiB a file. Larger files need a chunked upload: a new message, so a schema change and an ADR.
- Exposing `files.write` needs an ADR (ADR-0080 keeps it off). A narrower `files.drop` (node-chosen folder, no path from the client)
  is safer than the general writer. It must be listable in `signed_commands` and signable by a project-limited device for its own
  projects. Risky change: approvals, protocol and the threat model (T53) get an independent review.
- Cost: large.

**(c) Chat only: attach the file.** A file dropped on a chat goes with the prompt as an attachment (ACP's resource content), and
terminals get nothing. It needs `AgentPrompt` to carry content beyond text: a schema change and an ADR. It also needs a size bound
and the same node-side storage question as (b). Cost: large, and it leaves the terminal case, the one people expect, unanswered.

## Recommendation

(a) now: it is what Mac terminals do, it adds no new authority and no schema, and it is honest about other machines. (b) only if
people ask to drop files on agents on other machines; then as an ADR with `files.drop` as above. (c) with a later ADR for rich chat
prompts, if ACP attachments are wanted for their own sake.

## Quoting, as built (F2424, F2425)

The page cannot know a pane's shell, so it uses one form per system that every shell it may be reads as the dropped names and nothing
more.
- **macOS and Linux** (sh, bash, zsh, fish, pwsh): a name of letters, digits and `_ + : . / -` as it is; anything else in double quotes. A
  name with what any of those shells still reads inside double quotes is not pasted: `$`, a backtick, `\`, `!` (bash and zsh history),
  `"` or a typographic double quote (U+201C to U+201E, which pwsh reads as `"`). `'` and the typographic single quotes are plain inside
  double quotes in all of them, so `it's` and `John’s file` are pasted. History: single quotes were the first form, and real shells
  in CI broke it twice. fish reads `\'` inside them as an escape, so `a\';cmd #` ran `cmd` (F2424, run 47424308369). pwsh closes them
  at U+2018 to U+201B and reads `'\''` as more words, so `a’; echo PWNED; ’b` and `a'; echo PWNED #` ran `echo` (F2425, run
  47428475394).
- **Windows** (cmd, PowerShell 5.1, pwsh): a name of letters, digits and `_ . : \ / -` as it is; anything else in double quotes. A
  name with `"`, `%`, `!`, `$`, a backtick or a typographic quote (U+2018 to U+201E, which PowerShell reads as quotes, so `”` closed
  ours) is not pasted.
- **Not built:** quoting for the pane's actual shell, which would paste names with `$` or `!` too. The window does not know a pane's
  shell (the node starts `$SHELL` or `%ComSpec%`, and reads the foreground program, but reports only agent kinds), so it needs a schema
  field: a maintainer decision (docs/backlog/decisions.md).

## Not measured

A real drop needs an unlocked screen (the review runs behind a locked one), so what the native handler reports on a Mac with
Finder, at 120% zoom and on a second display, is still to be seen by a person. Windows: seen on WHITE (2026-12-06, a person's drop from Explorer on a Shell, at 100 %); other zooms
and a second display are not. The Linux handler is not checked here.
