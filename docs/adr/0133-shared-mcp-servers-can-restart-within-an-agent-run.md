# 0133. Shared MCP servers can restart within an agent run
Status: Accepted
Date: 2026-11-27
Accepted: 2026-11-27 (maintainer approval in chat).

## Context

ADR-0122 distributes signed, scoped skills and MCP definitions. Its Amendment A gives a local program
server a secret through a node launcher and a single-use launch ID. A crash or transport reconnect
can leave a live agent unable to restart its server. A holder-backed agent can also outlive the node
that issued the launch ID. URL servers with secret headers currently fail closed. The node needs a
way to handle those lifecycles while preserving the signing, policy and secret boundaries.

## Decision

1. Keep an immutable launch binding to the exact verified item version, project, kind and agent run.
   A node-operated launcher requests a server instance over the run's own local endpoint. The node
   authenticates the endpoint, rechecks the run and binding, and rechecks currently trusted signer,
   scope, node policy and secret availability before each instance. A replacement item version
   requires an agent restart. The grant for one item never authorizes another item or run.
2. Replace the single-use launch ID with a run-scoped reference to that binding. The node admits at
   most one live instance for an item in a run. It issues a fresh instance only after a clean close
   or confirmed exit, with a five-second minimum between failed starts and at most six starts per
   minute per binding. A concurrent request, exhausted budget or uncertain liveness has a stable
   refusal. On node restart a holder-backed run may recover its binding only after the node proves
   continuity of that exact run and reconciles the prior instance. If the platform cannot prove that,
   the agent must restart. Keep binding and liveness metadata in node-owned state with no secret
   values. Remove it when the run ends.
3. Keep the approved program, arguments and secret names under the signed item and node policy.
   Resolve values on the node, deliver program secrets only to the approved process environment,
   and apply the existing environment restrictions. A process running under the same OS identity
   retains the access that ADR-0122 Amendment A documents. On observed removal, loss of signer
   trust or policy refusal, reject new instances and close any instance the launcher still controls.
   A remote removal becomes effective when the node receives and verifies it. When the node
   cannot refresh trust, it can keep a running server but refuse a fresh secret-bearing instance
   until it can verify the current item. Existing agents and unrelated tools continue to run.
4. For a URL server that needs secret headers, use a node-owned MCP stdio-to-HTTP bridge as a separate
   implementation step. The signed HTTPS endpoint is the sole destination. The node locally opts
   into secret-bearing URLs by exact origin and separately allows the secret names. Resolve headers
   on the node. Forbid redirects, forwarding credentials to another origin, prohibited destinations
   and secrets in configuration, command lines, diagnostics or protocol recordings. Reapply outbound
   policy after name resolution and bound connection time, response size and in-flight requests.
   Apply the original agent's outbound restrictions as well. Keep the bridge unavailable for an
   offline confinement profile or where the platform cannot enforce the applicable restrictions.
5. Record launch, refusal and termination outcomes on the node with item, run and reason, without
   values or resolved headers. The agent's existing started-with list describes its launch. Add
   any live status fields only after a separate schema decision. Preserve the existing per-kind
   manifest mechanism. Verify each additional kind's configuration path on a supported release
   before enabling it. This decision succeeds the single-use and secret-URL refusal passages of
   Amendment A as the respective implementation steps ship.

## Alternatives

- Keep a single-use ID and restart the agent after any server failure. This has a small state surface
  and forces an unrelated session interruption.
- Pass secrets in native client configuration or flags. Those locations outlive the launch or
  expose values to other readers. A node-owned launcher keeps the credential use scoped.
- Use a hub proxy. That would move credentials or the privileged outbound connection across the
  node boundary.

## Consequences

The node gains a bounded per-run lifecycle record and a local audit trail. Program restarts can
ship first. The URL bridge requires its own networking review and platform evidence before enablement.

## Verification

Use fake local program and HTTPS servers and generated secrets. Check concurrent requests, expired
bindings, crash and retry, same-run holder recovery, replacement runs, removal, policy change,
recovery without a fresh trust check and denial when instance liveness is unknown. Search launch
arguments, user configuration, logs, audit records and hub frames for the generated values. Exercise
redirect and destination refusals, bounded requests and bridge shutdown with a synthetic endpoint.
Run the launcher cases on Linux, macOS and Windows for each supported lifecycle path.

## Status of the build

Program restarts (decisions 1–3, 5 in part): built (2026-11-27). The launch id is a run-scoped binding (`crates/agora-node/src/shared_items.rs`
`Launch`): the node keeps it until the agent ends, admits one instance at a time (a second ask is `instance_live`), refuses a start within
5 s of a bad end (`too_soon`) or past six a minute (`start_budget`), and judges the item again before each instance. `agora mcp-launch`
keeps its connection open while the server runs, says `agora/shared_launch_started` (the server's pid) and `agora/shared_launch_ended` (its
exit code), and closes the server on `agora/shared_launch_close`, which the node sends when the item is removed, changed, no longer
trusted or out of policy, or the agent ended (`mesh_server.rs` `LaunchesHeld`, `launch_notice`). A connection that ends without the
end said is a drop: a server whose process the node can tell (pid, start time, boot) and that still runs keeps the binding taken; on
Windows the server is in the launcher's kill-on-close job (`agora_platform::spawn_bound`), so the drop is its end. Asked while the node
still lets the previous server go, the launcher asks again for up to 8 s. Review of 905cd3fe: each grant has a generation, and the launcher's notices count only for the grant its connection was given (a stale connection cannot free a newer instance); the server leads a process group of its own on Unix and is killed with all it started (on close, and after it ends); the launcher closes its server when its connection to the node ends (the agent ended, or the node stopped or restarted: a held agent's secret servers stop with a node restart and come back when the agent restarts; the node's own close notice at the end is best effort); a server that can neither be bound to the launcher nor told again by its process is not run (`unbound`). **Residual:** on Unix a launcher killed between starting its server and saying so leaves that server running unseen while the node frees the binding (a window of one write); the server leads its own process group, so a launcher killed outright (SIGKILL, or a signal to the tool's group) leaves its server running until its input closes, with the binding kept taken while it runs. Outcomes are logged on the node with agent, item and reason,
never a value. Tests: `a_shared_server_restarts_within_its_agents_run_within_bounds`, `launcher_notices_follow_the_instances_its_connection_holds`,
`crates/agora/tests/mcp_launch.rs`. Not built: recovering a binding after a node restart for a holder-backed run (the agent restarts), and an audit record beyond the node's log (the URL bridge is built, below).

URL bridge (decision 4): built (2026-11-28). Node policy `share.secret_urls = https://host[:port], ...` (exact origins, default none;
`shared_items::https_origin`). `SharedItems::servers_for` gives a server at a URL whose headers name secrets as `agora mcp-bridge --socket
<agent's socket> <item> <launch id>` (the same run-scoped binding as the launcher) only when its origin is listed, every secret is in
`share.secrets` and held, and agents are not kept off the network (`worktree-offline`: `bridge_unavailable`); otherwise
`secret_url_not_allowed`. The launch answers `{url, headers}` with the secrets filled, judged again against today's list. The bridge
(`crates/agora/src/mcpbridge.rs`) checks the URL (`https://`, no user information), resolves the name itself and keeps the first public
address (loopback, private, link-local, 100.64/10, multicast, documentation, benchmarking, 0/8, 240/4, ULA, site-local, NAT64, and the IPv4 inside IPv4-mapped, IPv4-compatible and 6to4 forms refused),
and carries each MCP message as one POST through the system's own `curl` (already how `agora update` and agent installs fetch), found
only at fixed places (`/usr/bin`, `/bin`, `/usr/local/bin`, `/opt/homebrew/bin`; Windows' system folder), never through the agent's
`PATH`, and started with a cleared environment (Windows: only `SystemRoot`, from the system): `-q` (no `.curlrc`),
`--noproxy *`, `--proto =https`, `--max-redirs 0`, `--connect-timeout 10`, `--max-time 600`, `--resolve host:port:<checked address>` (not needed for an address in the URL),
and the URL, headers and message on `curl`'s standard input (`--config -`), never its command line. It reads a JSON answer or an event
stream, up to 8 MiB for the whole answer (a longer event stream is cut there and the request said failed), keeps `Mcp-Session-Id`, carries at most 8 requests at once, says a request it could not carry as a JSON-RPC
error with `share.bridge_failed` and the HTTP status (never a header), and holds the binding like the launcher (its own pid; it ends
on the node's close or when its connection ends). Tests: `a_url_server_with_a_secret_header_goes_through_the_bridge_only_to_a_listed_origin`,
the policy line, and the bridge's own (destinations, what reaches `curl` where, answers, and a whole request through a stand-in
`curl`; review of ddab2c73 by agora-ac: the fixed `curl` and the cleared environment). The server's own event stream and the session's end: built (2026-11-29). Once the server names a session (`Mcp-Session-Id`), one
listener GETs the stream (`Accept: text/event-stream`, the session, the item's headers on `curl`'s input as for a POST, the same pinned
address and limits, 8 MiB per connection) and carries each message out; when it ends the bridge listens again after 1 s, doubling to 30 s;
a server that answers 405, 404, 400, 501 or anything but an event stream offers none and is never asked again. When the bridge ends (the
agent's tool closed its side and every request is answered, or the node said stop) a session it holds ends with a `DELETE` (its answer not
looked at). Tests: `mcpbridge.rs` `the_listen_and_end_requests_carry_the_session_and_no_body`,
`the_servers_own_stream_is_carried_or_left_and_the_session_ends_with_a_delete`. Threat-model T81.

