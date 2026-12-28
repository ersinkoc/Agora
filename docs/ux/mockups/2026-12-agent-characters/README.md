# Agent characters: an emoji family (t-16274)

Visual exploration requested by the maintainer on 2026-12-28. This is a standalone design surface, not a change to the live window,
the agent manifests, identity persistence, settings or the state-ring contract. Open [index.html](index.html) directly in a browser;
`?theme=light` opens the other theme. Assets and scripts are local, with no server or new dependency.

The subsequent [application integration decision](integration-plan.md) names the assigned owner, start condition, release target
and initial Logo / Character / Emoji preference. The [colour matrix](colour-matrix.html) shows how the SVGs take every agent colour.

Six original silhouettes extend the Office's existing visor, pilot, scout, orb and console vocabulary; a soft star covers another kind.
The provider names in the mockup are illustrative family associations, not new official logos or fixed instance identities.
Several agents of one kind still need their visible name/number; a family character alone cannot distinguish every instance.

| Character | Example family | Unicode fallback |
| --- | --- | --- |
| Visor | Codex | 🤖 |
| Pilot | Claude Code | 🧑‍🚀 |
| Scout | WrongStack | 👾 |
| Orb | Antigravity | 🛸 |
| Console | OpenCode | 💻 |
| Spark | Another kind | ✨ |

The **Character / Emoji / Logo** buttons compare the same agent in list, conversation and card contexts. The Logo example uses the
repository's already-vendored provider marks, with an initial fallback for another kind. No illustration replaces a provider logo
in the application. Unicode emoji vary by operating system; the six custom SVGs have consistent silhouettes.

## Deliverables

- [concept.webp](concept.webp): first GPT Image art-direction reference, generated with the built-in image tool and converted to
  WebP for size, preserving its original alpha exactly. Never imported into the app or its bundle. The renderer added glow despite
  the prompt; the small SVGs are the clean production candidates.
- [prompt.txt](prompt.txt): exact final generation prompt; no project name, user data, code or screenshots were sent.
- [svg/](svg/): six static SVGs and six subtly animated working variants, all with a transparent canvas and no embedded bitmap,
  script, font or external URL. The default palette is illustration-only. Override `color`/`--character-shell`, `--character-ink`
  and `--character-eye` when inlining; the preview uses the existing `--agent-*` tokens and state tokens independently.
- [manifest.json](manifest.json): asset paths and Unicode fallbacks. [characters.js](characters.js) is the original vector source;
  [build-assets.mjs](build-assets.mjs) regenerates the assets with `node docs/ux/mockups/2026-12-agent-characters/build-assets.mjs`.

## Motion and state

The live-state ring stays outside the character, like the existing window: working arc, notched needs-you ring with a dot, complete
finished ring, heavy failed ring and lower idle half. Facial expressions add personality without being the only state cue. The
state's word is visible beside the hero; decorative copies are hidden from assistive technology. Conversation author marks have no ring.

Only working and needs-you loop; a finished character settles once with the existing duration/easing tokens. Idle and failed stay
still. Only transform and opacity animate. The motion checkbox pauses the page; `prefers-reduced-motion` stops both the page and
the exported working SVGs. Working exports are explicitly **working-only**: a consumer must swap them for the static asset when
the agent stops, becomes quiet, disconnects, leaves view or the document is hidden. Those runtime hooks are not implemented here.
No animation or performance result is claimed for a live fleet.

## Checks

The preview includes six silhouettes at 16, 24 and 40 CSS pixels, dark/light themes, a 30-agent grid and responsive phone layout.
See [validation.md](validation.md) for the actual browser checks and screenshots. A real feature would still need Fluent strings,
the existing kit/state-ring component, selection persistence, reachability coverage and the normal web checks before integration.
