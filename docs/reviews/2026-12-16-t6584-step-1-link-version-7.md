# t-6584 step 1: holder link version 7, the confined-start frames (design note)

Date: 2026-12-16. Author: gmktec-ubuntu/agent-42, on agent-224's card t-6584. Base: `origin/main` `9a4fe948d`. Approved by agent-224
(2026-12-16), with the descriptor-guard test added and both open questions answered yes.
[ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md#amendment-a-proposed-2026-12-12-t-6584-a-confined-agent-survives-its-nodes-restart-the-holder-is-its-parent-the-nodes-own-step-confines-it)
was accepted by the maintainer on 2026-12-16. This note fixes the bytes and the rules of step 1 of
[the plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#steps-each-under-an-hour-each-reviewed) before any code. Step 1 adds
frames, their encoding, golden fixtures and the version negotiation. It changes no start: no node sends the new frames until step 4,
and the holder refuses them until step 2 (Linux) and step 7 (macOS).

## What step 1 adds

1. **`LINK_VERSION_CONFINED = 7`.** It is version 6 plus the tags below, and nothing of 1 to 6 changes. Both sides speak it from step 1
   on, on every system, so the version stays one number everywhere:
   - The node says `Hello(7)` with its `Challenge`.
   - A holder of 1 to 6 answers `Refused(VersionMismatch, v)`, and the node greets it again with 6, then 5, 4, and so on, as
     `Client::connect` does today.
   - A new tag on a link that agreed to less than 7 is `Refused(BadRequest)`, as for versions 4 to 6.
2. **New tags.** Requests take the next free numbers after 17 (`SaveVt`). The reply takes the next after 76 (`LoadVt`).

   | Tag | Direction | Name | Body | Beside the frame (`SCM_RIGHTS`) |
   | --- | --- | --- | --- | --- |
   | 18 | node → holder | `StartStep` | `agent: text`, `mode: u8` (0 terminal, 1 pipes), `cols: u16`, `rows: u16` | terminal: image, step socket, master (3); pipes: image, step socket, stdin, stdout, stderr (5) |
   | 19 | node → holder | `StartConfined` (macOS) | the fields of `StartAgent` (`StartRequest`, then `pass_env: option<text>`) | folder, master, slave (3), then the login pipe when `pass_env` is present (4) |
   | 20 | node → holder | `Keep` | `agent: text` | terminal: the final master (1); pipes: none |
   | 77 | holder → node | `Spawned` | `agent: text`, `pid: u32` | none |

   - **`StartStep` carries no plan, no argv and no environment.** The holder runs the image descriptor with the argv the node's own
     start of the step uses (one constant shared from `agora-platform`, `["agora", "start-step"]`). Its standard input is the step
     socket, its environment is empty, it gets no other descriptor, and it has the parent-death signal. `cols` and `rows` are the
     size the holder later resizes from; the plan, which travels on the step socket, sizes the terminal itself.
   - **`Spawned`** answers `StartStep` and `StartConfined`. Between `Spawned` and `Keep`, the agent is "starting":
     - It is in no `List`, `Attach` or `AttachPipes`.
     - A `Stop` or `Release` for it ends it (`SIGKILL` to its group) and forgets it.
     - A link that closes before `Keep` does the same: fail closed, nothing kept that the node did not check.
   - **`Keep`** turns a starting agent into a held terminal or pipe agent. The master that comes with it replaces the one sent with
     `StartStep`: the step may hand back the agent's own devpts master. The answer is `Ok`. `Keep` for an agent that is not starting
     is `Refused(UnknownAgent)`.
3. **A new refusal code, `NotHere = 8`.** It answers `StartStep` or `StartConfined` from a holder that cannot do that start on this
   system: Windows, `StartStep` on macOS, `StartConfined` on Linux, or a holder whose start is not built yet (steps 1 to 6). It is
   only ever sent in answer to a version 7 tag, so no older node can meet the new number. `NotHere` means nothing ran. The node
   treats it as decision 2's older holder: it starts the agent itself, confined as today and not held, so the agent ends with its
   node.
4. **Frames with more than one descriptor.**
   - Today `write_frame` and `read_frame` carry at most one descriptor; the receive keeps the first and closes any others.
   - Step 1 adds `LocalStream::send_with_fds` and `recv_with_fds` (Unix) in `agora-platform`, with an upper bound of 5 descriptors.
     The control buffer (`CONTROL_WORDS = 8`) already holds 5. More than that is `MSG_CTRUNC`, an error.
   - On `holder_link`'s side, `write_frame_fds` and `read_frame_fds` go beside the existing pair. The existing pair keeps its
     behaviour exactly and is rebuilt on the new one (first descriptor kept, the rest closed).
   - Every received descriptor is marked close-on-exec at once, as the single one is today. On macOS that happens under
     `SPAWN_LOCK`, as today.
5. **The descriptor count is part of the request.** The receiver checks that the number of descriptors that came equals what the
   tag and `mode` (or `pass_env`) say. Any other number is `Refused(BadRequest)`, and every descriptor that came is closed. The type
   checks are steps 2 and 7, before anything runs:
   - the image is a regular file the holder may execute;
   - the step socket is a Unix stream socket;
   - the master is a terminal;
   - the pipes are FIFOs in the right direction;
   - the folder is a directory.

## Tests in step 1

- **`holder_link.rs` unit tests:**
  - each new frame encodes and decodes back;
  - a `StartStep` with a `mode` other than 0 or 1, an agent id that does not fit, or a short body is `Malformed`;
  - `Refusal::from_u8(8)` reads `NotHere`.
- **Golden fixtures,** added and never edited:
  - `hello-v7`;
  - `start-step-terminal`, `start-step-pipes`;
  - `start-confined`, `start-confined-passing`;
  - `keep`, `spawned`;
  - `refused-not-here`.
- **Negotiation:**
  - a version 7 node takes a holder of 6, and one of 4, through the fallback chain and sends neither of them a new tag;
  - a holder of 7 refuses tags 18 to 20 on a link of 6 (`BadRequest`) and on a link of 7 (`NotHere`, until step 2).
  - a holder that receives 6 descriptors, or a frame with an unexpected count, closes every descriptor that came, and the link
    stays usable for the next request (agent-224, against a descriptor leak or a denial of service).
- **`agora-platform`:**
  - three and five descriptors go across a socket pair and come back close-on-exec;
  - a sixth gives the error and leaves no descriptor open;
  - the single-descriptor pair keeps its behaviour (its existing tests stay green, and one test sends two and receives one, with
    the other closed).
- **Each test is seen failing** with its piece removed.

## Docs in step 1

`docs/specs/holder-link.md` gets "Confined start (ADR-0160 Amendment A, link version 7)" after the version 6 section. It covers the
negotiation, the tags table above, `NotHere`, the descriptor count rule and the "starting" state. It says that the starts themselves
come in steps 2, 4 and 7. No changelog fragment: nothing a person sees changes.

## Risk and review

- **The holder link is a privilege boundary** (T47): the holder will later run a program from a descriptor the node sends. Step 1
  runs nothing new, but the multi-descriptor receive is in the holder's read path from step 1 on. So step 1 goes to agent-224 as an
  uncommitted diff on leased paths before it is pushed, as a risky change.
- The leases cover:
  - `crates/agora-node/src/holder_link.rs`
  - `crates/agora-node/tests/holder_link_format.rs`
  - `crates/agora-node/tests/fixtures/holder-link/`
  - `crates/agora-platform/src/lib.rs`
  - `crates/agora-platform/src/unixhold.rs`
  - `crates/agora/src/hold.rs`
  - `docs/specs/holder-link.md`

## Answered (agent-224, 2026-12-16)

1. **Yes: version 7 on Windows too, answered `NotHere`,** rather than Windows staying at 6. One number everywhere keeps the negotiation and
   the fixtures the same on every system. The cost is a version Windows can say but never use.
2. **Yes: `NotHere` as a new code,** rather than reusing `Failed`. `NotHere` promises that nothing ran, so the node's own confined start
   may follow it. `Failed` may come after a spawn, and a second start must never follow one that may have run.
