# Protocol schema

Source of truth for every protocol message (ADR-0006). Format: Protocol Buffers, proto3 (ADR-0009).
Generated code is never edited by hand and is not committed. Published messages are never changed; see
`docs/specs/protocol.md`.

## Layout

`schema/agora/v1/*.proto` holds protocol generation 1. A new generation gets a new directory (`v2/`).
Never reuse or renumber a field; add new fields and messages instead.

## Breaking changes

`agora-schema-check` (`tools/schema-check`) compares the schema with a base. Renaming, retyping, or removing a
field, message, enum, or enum value fails it, as does changing a published field's oneof membership or wire
encoding options, enum alias precedence, or a proto2 enum's implicit default. Additions are allowed.
`scripts/check-schema.sh [<base>]` runs it together with the fixture rule below, against `origin/main` by
default: run it before pushing any change under `schema/` or `crates/agora-protocol/` (AGENTS.md). The
release workflow runs it against the previous `v*` tag before it builds anything, and CI's `schema-breaking`
job against the latest `v*` tag when CI is started. The golden tests alone do not catch every breaking
change (they fill in only the first arm of each oneof).

## Golden fixtures

`schema/fixtures/v1/` holds a binary (`.bin`) and proto3-JSON (`.json`) fixture for every message. A fixture is
never edited, only added. `scripts/check-schema.sh` refuses a fixture changed, removed or retyped since its base.
`cargo test -p agora-protocol --test golden` checks their binary and JSON round trip. For new messages run it with
`AGORA_WRITE_FIXTURES=1` (existing files are never overwritten).

## Adapter conformance

`schema/fixtures/adapter/minimal.transcript.json` is a JSON-RPC transcript every L3 adapter must be able to play.
`adapters/examples/minimal-python/` is a standard-library-only adapter that passes it; the test lives in
`crates/agora-protocol/tests/adapter_conformance.rs`.

## Generating code

- **Rust:** automatic. `crates/agora-protocol/build.rs` compiles the schema with `protox`, a pure-Rust
  protobuf compiler, so `protoc` is not needed. Types are in `agora_protocol::v1`.
- **TypeScript:** `cd apps/web && npm ci && npm run gen` writes `apps/web/src/gen/` (via protobufjs).
