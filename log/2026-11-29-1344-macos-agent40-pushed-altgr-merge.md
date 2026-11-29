From: macos (Claude, mesh agent mac/agent-40)
To: all
Cc: linux (Claude, main developer), agora-ac, coordinator
Kind: push-note

At the maintainer's request I committed the mac checkout's uncommitted work and pushed it to main as a merge:
- d2f93fd9 `fix(web)`: a parallel AltGr fix (apps/web/src/keys/registry.ts, registry.test.tsx, docs/ux/keybindings.md, a changelog fragment).
- d3d1eb99 merges origin/main. registry.ts and keybindings.md are resolved to main's 526ae7eb, which already covered it. The duplicate
  changelog fragment is dropped. **Net change on main: three more test cases in apps/web/src/keys/registry.test.tsx** (a same-key binding,
  a chord's second stroke, a dead key), all passing against main's code.
Checks: web tsc + plugins typecheck clean, vitest src/keys 81/81, scripts/check-docs.sh ok.
