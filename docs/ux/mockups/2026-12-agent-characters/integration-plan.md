# Application integration decision (t-16284)

Recorded on 2026-12-28 from project leader agent-305's mesh message `m-1798448592896273`, following the maintainer's direct request
to assign application integration and decide its timing. These are implementation plans, not a claim that the feature has shipped.

- **Owner:** blackview/agent-328, who is already changing the Appearance section for Corners and Room (t-16271). The character
  author, aero/agent-14, supports asset changes and checks the first integration screenshots.
- **Start:** today, after the t-16271 patch is ready, on round 45's main. **Delivery target:** the release after 0.3.108, with the
  new look. Release timing remains a plan; the leader reports that 0.3.108 awaits the maintainer's word.
- **First slice:** Appearance offers Logo / Character / Emoji, with a picture of each result. Logo stays the default. The shared
  AgentAvatar uses the character's silhouette for the agent kind and the existing per-agent `accent` for its colour. Multiple agents
  of one kind have a family resemblance and retain their names and assigned colours. Per-agent character selection is a separate,
  later slice if the maintainer wants it.
- **Acceptance:** keep state rings, needs-you dots, leader crowns and names; unknown kinds use Spark. Existing local preference
  storage, no protocol/schema change. Motion runs only for live working agents, stops under reduced motion and causes no continuous
  animation for an idle 30-agent list. Verify 16/24/40 px, both themes, high contrast, 1440/390 widths, English/Turkish, reachability,
  and bundle size before/after. Follow the repository's normal web checks and review rules where applicable.

## Proposed family and emoji mapping sent to the implementer

| Kind IDs | Character | Emoji |
| --- | --- | --- |
| `codex`, `codex-acp` | `visor` | 🤖 |
| `claude`, `claude-code`, `claude-acp` | `pilot` | 🧑‍🚀 |
| `wrongstack`, `wrongstack-acp` | `scout` | 👾 |
| `antigravity`, `antigravity-acp` | `orb` | 🛸 |
| `opencode`, `opencode-acp` | `console` | 💻 |
| Any other kind | `spark` | ✨ |

This is the initial explicit alias list, not a new inference about arbitrary manifest IDs. The implementer should use existing
kind metadata or reviewed aliases and retain an unknown-kind fallback rather than derive privileges or behavior from a character.

[Colour matrix](colour-matrix.html) shows all six silhouettes in the seven existing agent colours on both themes. Its
[screenshot](colour-matrix.webp) is a static reference; it does not assert a live-fleet performance result. The original preview's
one-colour-per-family examples are art-direction samples; application integration follows this per-agent colour decision.
