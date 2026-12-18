# 0006. Schema-first, append-only protocol
Status: Accepted
Date: 2026-11-06

## Context
Node, hub, clients, adapters, and plugins will be written in several languages and released independently.
Incompatible wire changes would break deployed nodes and third-party adapters.

## Decision
- All messages are defined in `schema/` and generated for Rust, TypeScript, Go, and Python.
- Handshake negotiates protocol generation and capabilities.
- Published messages are immutable; changes add new messages or capabilities. New fields are optional;
  enums include `Unknown`.
- The concrete schema format is decided in a follow-up ADR (open question Q2).

## Consequences
- Golden fixtures for every published message; CI fails if one changes.
- Some duplication over time is accepted in exchange for compatibility.

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- The concrete schema format was decided by ADR-0009 (open question Q2 is closed). Only Rust and TypeScript are generated; Go and Python stay open (`docs/architecture.md`).
- **Amendment (2026-12-13, decided as item 34 (b) of [decisions.md](../backlog/decisions.md), t-6773; written 2026-12-18,
  t-10731):** bindings for a language other than Rust and TypeScript (Go, Python, any other) are generated when a consumer needs
  them, not ahead of one. The decision's first line therefore reads "generated for Rust and TypeScript, and for another language
  when a consumer needs it". Third-party adapters keep using JSON-RPC over stdio (ADR-0010), which needs no generated bindings.
- "CI fails if one changes": CI runs only when started by hand. The gate is `scripts/check-schema.sh`, which every machine runs before a schema push; the CI and release workflows run it against the latest release.
