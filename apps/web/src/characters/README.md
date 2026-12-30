# Agent identity artwork (t-16383 and t-16920)

This module contains data only: forty-one original family SVG masks, fourteen picker-only masks, Unicode fallbacks and reviewed kind aliases. It has no React, preference,
DOM, timer or fetch dependency. Use `loadCharacters()` from `load.ts` after the person selects Character or Emoji; use type-only
imports for its types. The default Logo path must not import `catalog.ts` eagerly. If loading fails, keep the existing logo/initial.

```ts
const { characterForKind } = await loadCharacters();
const character = characterForKind(kind); // stable frozen { id, svg, emoji }
```

`svg` is a trusted bundled `data:image/svg+xml;charset=utf-8,...` **alpha mask URL**, suitable for the existing avatar's mask-image
mechanism. It is not raw markup. Use the existing per-agent accent as the mask element's colour; a separate SVG image document
cannot inherit its parent's currentColor. The face is a transparent opening and the eyes/mouth have positive alpha, so a mask
preserves the expression without baking in a theme or adding an opaque face. There are no IDs, paint servers or embedded resources.
The first six silhouettes follow the [original artwork](../../../../docs/ux/mockups/2026-12-agent-characters/README.md), with small-size
refinements: Pilot has a taller helmet, Orb a wider saucer and Console a monitor stand. Eye and mouth openings stay transparent.
The Pilot, Console and unknown-kind emoji candidates use single Unicode characters (fox, puzzle piece and blue diamond); actual
colour emoji rendering remains platform dependent. The static SVG comparison shows monochrome emoji outlines, not browser font output.

The containing AgentAvatar still owns accessible names, needs-you dots and leader crowns. StateAvatar still owns its state ring.
The data has no state or motion: any working animation belongs to the consumer, follows its live/quiet/away state and stops for
reduced motion. Do not mount a permanently animated image for an idle or disconnected agent.

Unknown, missing and custom kind IDs use Spark with 🔷. Every kind in the 47 current agent manifests has its own reviewed family drawing and emoji. Registry Codex, Claude and OpenCode reuse their dedicated families; Copilot and Kimi launch variants intentionally share their respective product identity. Logo mode keeps the existing provider marks. Aliases are exact; prototype property names cannot select an unrelated record.
Returned records, the catalog and its ID list are frozen and reused, so lookup creates no SVG string or object for each avatar.

These reviewed family aliases stay separate from the provider-logo lookup. `net/kindIcons.ts` imports registry metadata and eager
asset globs, which would add unrelated runtime dependencies to this small lazy data module. A provider logo also is not always an
agent family: Antigravity and Gemini share a logo today, while their kind IDs remain distinct. A future shared metadata-only alias
table can unify the overlapping names without importing the logo resolver; custom or newly registered tools safely keep Spark.

`catalog.test.ts` checks aliases/fallbacks, immutable identity, decoded SVG XML and allowed element/attribute names, neutral fills,
size, absence of scripts/resources/IDs/animation, and the lazy loader contract. The integration owner must still verify the actual
application chunk graph, app sizing, visual states and reachability before the feature ships.

## Reviewed registry identities

The artwork uses original generic object silhouettes, separate from provider logos and mascots. The artwork is checked at 11, 17, 22 and 40 px in both themes during design. Every known registry family now has a dedicated drawing in the Character look. The same static mask is used in every state; the consumer owns status and motion.

Unicode age is the assignment version from [Unicode 13 DerivedAge.txt](https://www.unicode.org/Public/13.0.0/ucd/DerivedAge.txt), not a promise that every older OS has a colour glyph. All added emoji use a single code point assigned in Unicode 13 or earlier, without ZWJ or variation-selector sequences. The three dedicated registry aliases are omitted below: registry-codex-acp / Visor 🤖; registry-claude-acp / Pilot 🦊; registry-opencode / Console 🧩.

| Kind | Character | Emoji | Unicode |
|---|---|---|---|
| registry-amp-acp | megaphone | 📣 | 6.0 |
| registry-auggie | robot-palm | 🦾 | 12.0 |
| registry-autohand | mitten | 🧤 | 10.0 |
| registry-bob | cap | 🧢 | 10.0 |
| registry-cline | spool | 🧵 | 11.0 |
| registry-codebuddy-code | buddies | 🤝 | 9.0 |
| registry-cortex-code | brain | 🧠 | 10.0 |
| registry-corust-agent | bolt | 🔩 | 6.0 |
| registry-crow-cli | kite | 🪁 | 12.0 |
| registry-cursor | compass | 🧭 | 11.0 |
| registry-devin | skater | 🛹 | 11.0 |
| registry-dimcode | bulb | 💡 | 6.0 |
| registry-dirac | keyboard | 🎹 | 6.0 |
| registry-factory-droid | factory | 🏭 | 6.0 |
| registry-gemini | goggles | 🥽 | 11.0 |
| registry-github-copilot | parachute | 🪂 | 12.0 |
| registry-github-copilot-cli | parachute | 🪂 | 12.0 |
| registry-glm-acp-agent | set-square | 📐 | 6.0 |
| registry-goose | toolbox | 🧰 | 11.0 |
| registry-grok-build | yoyo | 🪀 | 12.0 |
| registry-harn | rope-knot | 🪢 | 13.0 |
| registry-junie | sunflower | 🌻 | 6.0 |
| registry-kilo | amphora | 🏺 | 8.0 |
| registry-kimchi | cabbage-leaf | 🥬 | 11.0 |
| registry-kimi | crescent | 🌙 | 6.0 |
| registry-kimi-code | crescent | 🌙 | 6.0 |
| registry-kiro | bell | 🔔 | 6.0 |
| registry-minimax-code | nest-doll | 🪆 | 13.0 |
| registry-mistral-vibe | drum | 🥁 | 9.0 |
| registry-muse-code | palette | 🎨 | 6.0 |
| registry-nova | telescope | 🔭 | 6.0 |
| registry-pi-acp | pie-slice | 🥧 | 10.0 |
| registry-poolside | swimmer | 🏊 | 6.0 |
| registry-qoder | key | 🔑 | 6.0 |
| registry-qwen-code | planter | 🪴 | 13.0 |
| registry-sigit | clipped-note | 📎 | 6.0 |
| registry-stakpak | backpack | 🎒 | 6.0 |

## Small-size refinements

Devin uses a long, flat skateboard with gently raised ends and no face, so it remains recognisable at 11 px. Kimchi uses a long cabbage leaf with broad waves, one lower central vein and an upper smiling face; its tapered silhouette is distinct from Junie's broad sunflower and separate leafy stem. Bob has a cap with a visor extending to one side. Sigit's face is on a note, with a plain paperclip attached to it.

The final nineteen SVG sources total 8944 B and gzip together to 1907 B. These are artwork figures, not minified application bundle measurements. All family emoji stay as reviewed in the earlier batches. The neutral Spark drawing is now reserved for unknown or custom kinds.

## Character fit in the window

Character marks fill eight ninths of the inner avatar: 16 px in an 18 px avatar, about 24.9 px in a 28 px avatar and 32 px in a 36 px avatar. The surrounding 24 / 34 / 44 px state rings, row height and assigned colours stay the same. Logo marks keep their 62% fit, including a logo shown while the catalog loads or after a loading failure. Emoji keep their existing 14 / 20 / 28 px font sizes.

`scripts/e2e-agent-character-size.mjs` measures the rendered sizes in both themes, using real list, tab, conversation and phone views with fake agents. The Settings choices remain in `scripts/reachable.json`.

The picker offers twenty-four named drawings: ten family drawings and fourteen picker-only drawings, including Watering can, Boomerang and the twelve additions reviewed together at 18, 28 and 36 px in both themes. Picker-only drawings do not change any kind alias or the forty-one emoji choices. A shipped choice ID keeps the same drawing and meaning. The palette scrolls within the dialog, brings the saved choice into view on open or mode return, and uses three columns with wrapping names below 360 CSS px. `characterForId()` returns only a frozen built-in record, with an own-key guard; unknown IDs return nothing. `ids.ts` and `choiceIds.ts` contain identifiers only and may be read before the artwork loads. Personal choices use the browser cache (`net/agentLooks.ts`) and the person’s opaque `agent_looks` setting (`net/agentLooksSync.ts`, ADR-0140 Amendment A). The existing keyed settings engine merges timestamped choices and resets across that person’s devices; older hubs keep the browser copy and safe mode does not sync. The general Logo / Character / Emoji preference remains device-local. The picker and its words load only when opened.
