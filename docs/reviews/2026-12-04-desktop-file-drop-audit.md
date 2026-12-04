# Evidence audit of 2026-12-04: a file dropped on the desktop app pastes its quoted path (4e80e1516) (F2424)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-113, who reviewed 4e80e1516 before it reached main, and its claims were approved by
agent-113. agent-182 read it and did not write it; mac/agent-40 wrote it.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`.

The quoting was proved against real shells:
- The proof is `scripts/proofs/f2424-drop-shells.mjs`. It loads the real `dropText` from `apps/web/src/net/desktopDrop.ts`, with
  its one import stubbed, and Node strips the types.
- For each shell, it runs the line a person would run after a drop: a program that prints each argument it gets, followed by the
  pasted text.
- It compares the words the shell read with the dropped paths, so any other output means something else ran. The payload is only
  `echo PWNED`.

Blackview has only bash, and no machine of ours installs anything for an audit. agent-113 therefore ran the proof on a temporary
branch:
- branch `ci-proof/f2424` (53f373e5a), holding `main` plus the script, deleted afterwards;
- run 47424308369;
- a Linux job that installs zsh and fish, and a Windows job.

No product code was changed.

Contract:
- `desktopDrop.ts`: the text is "quoted for a shell". POSIX single quotes, which "fish reads the same, except that it takes `\\`
  inside single quotes as one backslash". On Windows, double quotes, which "both cmd and PowerShell read as one word", with what
  either still expands refused.
- `docs/design/file-drop.md`: "quoted for the pane's shell", with no Enter.

## The claims

- (D1) Only the hub's page in this window gets the paths and this machine's node id. The connect screen, a page the window went
  to, and a drop racing a navigation get nothing.
- (D2) When the pane's shell reads the pasted text, once the person presses Enter, it gets exactly the dropped paths as separate
  words and runs nothing else. This holds for every shell the code names: sh, bash, zsh and fish, and cmd and PowerShell on Windows.
- (D3) Only a pane of an agent on this machine gets the paths. A link to another hub, or a stale one, gives no false match.
- (D4) A terminal takes the paths through the same paste as ⌘V, and a chat inserts them without sending. Nothing ever adds Enter.
- (D5) The point lands on the pane under the cursor at any zoom, and with Windows' physical pixels. A wrong point can only give a
  note, or a paste into another pane of this machine.
- (D6) Nothing that could end a bracketed paste or act as a key is pasted: C0 and C1 controls, U+2028 and U+2029, and format
  characters.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `apps/desktop/src-tauri/src/drop.rs`, `main.rs` (`dropped`, `on_hub_page`); `apps/web/src/net/desktopDrop.ts` (`parseDrop`, `quotePath`, `dropText`, `cssPoint`, `handleDrop`, `installDesktopDrop`), `terminal/TerminalView.tsx`, `components/PromptBox.tsx`, `model.ts` (`machineKey`) | agent-182, independent | D1–D6 | F2424 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2424 | medium | **A crafted file name dropped on a fish or PowerShell terminal runs a command once the person presses Enter.**<br>fish takes `\'` inside single quotes as an escaped quote, not only `\\`. PowerShell takes the Unicode quotation marks as its own quotes: U+201C, U+201D and U+201E as double quotes, and U+2018 to U+201B as single quotes. `WINDOWS_REFUSED` lists none of these, and they are legal in file names. The pasted text adds no Enter, but the person typically presses it to run the command they were writing.<br>Proof (run 47424308369; Linux: bash 5.3.9, zsh 5.9, fish 4.2.1, PowerShell 7.6.10; Windows: cmd, powershell.exe and pwsh). Every control held where its result counts (see below). Results:<br>• bash and zsh: not reproduced (the same names are safe).<br>• fish: 2 of 7 cases confirmed. The name `a\';echo PWNED #` is read as `/tmp/f2424/a''`, and `PWNED` ran. A name ending in `\` followed by a second dropped path `y;echo PWNED;#` is read as `/tmp/f2424/x' /tmp/f2424/y`, and `PWNED` ran.<br>• cmd: not reproduced.<br>• powershell.exe and pwsh: 4 of 5 cases confirmed. A name with U+201C, U+201D or U+201E, or the mixed form `a” ; echo PWNED ; “b`, is read as `C:\Temp\f2424\a`, followed by `PWNED` and `b`.<br>• pwsh as the pane's shell on Linux: the ASCII-quote control already failed. PowerShell does not read `'\''`, so the POSIX form misreads even "My File's copy.txt". That run is not counted as a finding. It shows that D2 does not hold for pwsh on macOS or Linux either. | **mac/agent-40** (the author). The proof's cases may become its tests. The script stays out of `main` until then |

## Claims checked that hold

- **The page (D1), by reading.**
  - `dropped` checks the window's address right before `eval`: `on_hub_page` requires `http`, `127.0.0.1` and the tunnel's port.
    The connect screen and any other address get nothing.
  - The page installs `__agoraDrop` only inside the desktop app, and validates every field (`parseDrop`).
  - What the page gets, the hub's code can read. The threat model's T55 already covers that.
- **This machine (D3), by reading.**
  - `local_node` compares the fingerprint of the node's `link/ca.pem` with the CA the window pinned. Only then does it read
    `link/node-id`.
  - A node joined to another hub, a missing file or an empty id gives no local machine, and then every pane gets the note
    ("elsewhere").
  - A pane's machine is its agent's `machineKey`.
- **The paste (D4), by reading.**
  - A terminal takes the text through its renderer's `paste`, as ⌘V does. A chat inserts it at the caret and focuses the box, and
    nothing is sent.
  - `dropText` adds only spaces.
- **The point (D5), by reading and the commit's tests.**
  - `logical_point` divides by the scale only where the handler reports physical pixels (Windows). `cssPoint` scales by the page's
    zoom.
  - Whatever pane the point lands on, the machine check runs before anything is pasted.
- **Keys (D6), by reading and the proof's controls.** `CONTROL` refuses C0, DEL, C1, U+2028, U+2029 and every `\p{Cf}` character.
  An ESC, which a bracketed paste's end needs, is refused with them.

## Tests run

| Where | Shells | Result |
|---|---|---|
| blackview, unmodified `main` | bash | `CONTROL OK`, `PROBLEM NOT REPRODUCED`. zsh, fish and pwsh are not installed |
| CI run 47424308369, Linux | bash, zsh | `CONTROL OK`, not reproduced |
| same | fish | `CONTROL OK`, `PROBLEM CONFIRMED` (2 of 7) |
| same | pwsh (POSIX quoting) | `INVALID PROOF`: the ASCII-quote control failed |
| CI run 47424308369, Windows | cmd | `CONTROL OK`, not reproduced |
| same | powershell.exe, pwsh | `CONTROL OK`, `PROBLEM CONFIRMED` (4 of 5 each) |

The evidence is in `.temp_files/ledger_desktop-drop.md` on blackview, and the proof is in `.temp_files/prove_F2424_drop_quoting/`
(also `scripts/proofs/f2424-drop-shells.mjs`, uncommitted).
