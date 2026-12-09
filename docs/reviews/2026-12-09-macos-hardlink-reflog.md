# macOS: a confined agent cannot hard-link a file it only reads into its Git folder (2026-12-09, t-5383)

t-5315 and t-4618 rest on this: a hard link at a reflog can only give a second name to a file the agent may already write, so the
node's check of the link count adds no reach. On Linux, Landlock refuses the link (T8, audit F260/F261). This record measures macOS,
under the profile the node really gives a confined agent (`sandbox = worktree`).

## How

- A scratch node (`agora node run` from main 4bdd4c98a, its own `AGORA_HOME` and `HOME` under `~/.cache`, no hub), with the policy
  `sandbox = worktree` and `sandbox.read = <scratch>/ro`. The "agent" was a kind whose launch is `/bin/sh -c <probe>`: no real agent.
  `sandbox_check` on its process answered sandboxed.
- Canary files, all scratch: `ro/readonly.txt` (in `sandbox.read`: readable, not writable), `outside/canary.txt` (in no grant),
  `other/file.txt` (another folder, in no grant), and a file the agent wrote itself.
- Two starts: in the project's checkout (a selected folder), and with `--worktree` (a node-made worktree in the node's home, whose
  reflog is in the checkout's shared Git folder, `logs/refs` a write grant).
- Each probe ran `ln <source> <git common dir>/logs/refs/heads/<name>`, then appended to the branch's reflog and created a file there.
- To name the rules that decide it, the node's real profile text was written out by a scratch build (an uncommitted dump in
  `macos::wrap`), and the same `link()` (Python's `os.link`, so no `stat` of `ln`'s own) ran under `sandbox-exec -p` with that profile,
  removing one line, then combinations of lines.

## Result

| Source | Checkout start | Worktree start |
| --- | --- | --- |
| a file it only reads (`sandbox.read`) | refused, `EPERM` | refused, `EPERM` |
| a file outside every grant | refused, `EPERM` | refused, `EPERM` |
| a file of another folder, in no grant | refused, `EPERM` | refused, `EPERM` |
| a file it wrote itself (control) | **linked** (nlink 2, then 3) | refused, `EPERM` (see below) |
| appending to the branch's reflog | open | open |
| creating a file in `logs/refs/heads` | open | open |

So a confined agent on macOS cannot give a file it may not write a second name in its Git folder. The only file that can get one is a
file it may already write, which is the condition t-5315's argument (and t-4618's link-count check) assumes.

## What decides it (the real profile, bisected)

With the checkout start's profile, `link()` of the read-only file into `logs/refs/heads` was still refused with any single line removed.
It linked only with **both** of these removed:

- `(deny file-write*)`: the source is not writable. Minimal profiles confirm `link()` needs the source's `file-write-data` (and
  `file-read-data`) besides `file-write-create` at the new name. A deny of `file-write-unlink` alone does not stop it.
- `(deny network-outbound (remote unix-socket (subpath "/")))`: the profile's unix-socket rule (ADR-0083), which Seatbelt also applies
  to `link()` by path. The allow-list after it (the worktree, the private temp folder, the mesh socket) does not cover the source.

The file outside every grant needed one more removed: `(deny file-read-data (subpath "/Users") ...)`. Each of these rules alone refuses
the link, so loosening one of them does not open it.

The worktree start refused even the agent's own file. Bisecting that profile, the one line that decides it is
`(deny network-bind (local unix-socket (subpath "<node home>")))`: the worktree lies in the node's home, and the socket rule that keeps
the agent from binding a socket there also refuses a link with one end in the home and the other outside. Links inside the worktree,
and inside `logs/refs`, work. This is a side effect of a socket rule, not a designed file rule. It only narrows what an agent can do: appending to the reflog and
creating files in `logs/refs` (what a commit does there) still worked in the worktree start; a full `git commit` was not run.

## Not covered

- An unconfined agent (`sandbox = off`): it may write everything the user may, so a link adds nothing.
- `sandbox = worktree-offline`: not run. Its file rules are the same; its socket rules are built differently (the profile emits the
  unix-socket deny above only when `confine_sockets` is on and the start is not offline), so there the file rules alone decide.
- A later macOS version could stop applying the socket rules to `link()`. The file rules alone (`file-write-data` on the source) still
  refuse a read-only or unreachable source.
