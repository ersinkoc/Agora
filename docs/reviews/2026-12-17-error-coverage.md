# Stable error messages, 17 December 2026

The wire field is a string (`ErrorInfo.code` in `schema/agora/v1/common.proto`). The
[code table](../specs/error-codes.md) and Rust `ErrorCode::ALL` agree on 240 codes. The
window, CLI and TUI share the two `errors.ftl` catalogs. Their own catalogs cover
screen-specific wording. The Rust test in `crates/agora-protocol/src/error.rs` checks
both languages against the enum, including parameters and orphan messages.

| Check | English | Turkish |
| --- | ---: | ---: |
| Shared messages | 240 | 240 |
| Missing codes | 0 | 0 |
| Extra codes | 0 | 0 |
| Unresolved fields with all parameters supplied | 0 | 0 |
| Activity outcomes previously falling back to a code with machine and agent | 61 | 95 |
| Activity outcomes previously falling back to a code without either | 71 | 113 |

The last two rows count synthetic inputs across all codes at `d1cef75cc`. They measure
what the formatter can show, not how often a given error occurs in Activity.
The web test in `apps/web/src/net/errorText.test.ts` runs the table through Fluent
with all documented fields, just machine and agent, and no fields. It checks for
unresolved variables, the internal missing-value marker, undefined values and NaN.
The optional fields are `kind` for `node.policy_denied` and `reason` for
`agent.blocked` and `flow.not_enabled`.

## Window review

Three branches could put a code directly in a line of text.

- Activity used the code for an unfamiliar outcome or a sentence missing a necessary
  value. Dropping a missing word could also leave a sentence like “Try again in seconds.”
  After the change a parenthetical detail can be omitted. Other incomplete sentences
  use a general failure message (144 English and 145 Turkish cases with machine and
  agent, 162 and 163 without either). Details opens the code on request.
- Activity displayed every non-success outcome of a user command as a role. Only
  adding a person and changing their role record a role. The three roles have local
  names. Other failures follow the ordinary outcome path.
- Live and earlier conversations shared a fallback that inserted unknown notice
  codes into a sentence. Adapter notices have a separate vocabulary. Unknown and
  incomplete notices now offer Details too.

The other five shared formatter callers (board review, creating a folder, start
permissions, standby and GitHub connection) already supply local fallback messages.
This review covers the formatter and its callers. It does not simulate every
server failure or change command-line diagnostics.

Both shared catalogs now describe the agents reconnecting and locked files in plain
words. Literal command and configuration names stay as typed. The Turkish voice
test checks the shared messages along with the other Turkish catalogs.
