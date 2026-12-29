# Agent identity artwork (t-16383, part of t-16284)

This module contains data only: twenty-two original SVG masks, Unicode fallbacks and reviewed kind aliases. It has no React, preference,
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

Unknown, missing and custom kind IDs use Spark with 🔷. Registry Codex, Claude and OpenCode reuse their dedicated families. Six additional product families have original object characters: Gemini / Goggles, Cursor / Compass, GitHub Copilot / Parachute, Goose / Toolbox, Qwen Code / Planter and Kimi / Crescent. Other reviewed registry kinds share the Spark drawing in Character mode; their distinct emoji appears only in the Emoji look. Logo mode keeps their existing provider marks. Copilot and Kimi launch variants intentionally share their respective product identity. Aliases are exact; prototype property names cannot select an unrelated record.
Returned records, the catalog and its ID list are frozen and reused, so lookup creates no SVG string or object for each avatar.

These reviewed family aliases stay separate from the provider-logo lookup. `net/kindIcons.ts` imports registry metadata and eager
asset globs, which would add unrelated runtime dependencies to this small lazy data module. A provider logo also is not always an
agent family: Antigravity and Gemini share a logo today, while their kind IDs remain distinct. A future shared metadata-only alias
table can unify the overlapping names without importing the logo resolver; custom or newly registered tools safely keep Spark.

`catalog.test.ts` checks aliases/fallbacks, immutable identity, decoded SVG XML and allowed element/attribute names, neutral fills,
size, absence of scripts/resources/IDs/animation, and the lazy loader contract. The integration owner must still verify the actual
application chunk graph, app sizing, visual states and reachability before the feature ships.

## Reviewed registry identities

The added artwork uses generic object silhouettes, not provider logos or mascots. The masks are checked at actual 11, 17, 22 and 40 px, including a round needle Compass, matching Planter and a smiling Crescent. Goggles keeps its thicker eye stroke; Qwen uses 🪴 (Unicode 13). The same static mask is used in every state; the consumer owns status and motion. The six v2 SVG sources total 2852 B and gzip together to 740 B; individual gzip files are 255–316 B. These are artwork figures, not a minified application bundle measurement.

Unicode age is the assignment version from [Unicode 13 DerivedAge.txt](https://www.unicode.org/Public/13.0.0/ucd/DerivedAge.txt), not a promise that every older OS has a colour glyph. All added emoji use a single code point assigned in Unicode 13 or earlier, without ZWJ or variation-selector sequences. The three dedicated registry aliases are omitted below: registry-codex-acp / Visor 🤖; registry-claude-acp / Pilot 🦊; registry-opencode / Console 🧩.

| Kind | Character | Emoji | Unicode |
|---|---|---|---|
| registry-amp-acp | megaphone | 📣 | 6.0 |
| registry-auggie | robot-palm | 🦾 | 12.0 |
| registry-autohand | spark | 🧤 | 10.0 |
| registry-bob | spark | 🧢 | 10.0 |
| registry-cline | spool | 🧵 | 11.0 |
| registry-codebuddy-code | spark | 🤝 | 9.0 |
| registry-cortex-code | spark | 🧠 | 10.0 |
| registry-corust-agent | spark | 🔩 | 6.0 |
| registry-crow-cli | spark | 🪁 | 12.0 |
| registry-cursor | compass | 🧭 | 11.0 |
| registry-devin | skater | 🛹 | 11.0 |
| registry-dimcode | spark | 💡 | 6.0 |
| registry-dirac | spark | 🎹 | 6.0 |
| registry-factory-droid | factory | 🏭 | 6.0 |
| registry-gemini | goggles | 🥽 | 11.0 |
| registry-github-copilot | parachute | 🪂 | 12.0 |
| registry-github-copilot-cli | parachute | 🪂 | 12.0 |
| registry-glm-acp-agent | spark | 📐 | 6.0 |
| registry-goose | toolbox | 🧰 | 11.0 |
| registry-grok-build | spark | 🪀 | 12.0 |
| registry-harn | spark | 🪢 | 13.0 |
| registry-junie | sunflower | 🌻 | 6.0 |
| registry-kilo | spark | 🏺 | 8.0 |
| registry-kimchi | spark | 🥬 | 11.0 |
| registry-kimi | crescent | 🌙 | 6.0 |
| registry-kimi-code | crescent | 🌙 | 6.0 |
| registry-kiro | bell | 🔔 | 6.0 |
| registry-minimax-code | spark | 🪆 | 13.0 |
| registry-mistral-vibe | drum | 🥁 | 9.0 |
| registry-muse-code | spark | 🎨 | 6.0 |
| registry-nova | spark | 🔭 | 6.0 |
| registry-pi-acp | pie-slice | 🥧 | 10.0 |
| registry-poolside | spark | 🏊 | 6.0 |
| registry-qoder | key | 🔑 | 6.0 |
| registry-qwen-code | planter | 🪴 | 13.0 |
| registry-sigit | spark | 📎 | 6.0 |
| registry-stakpak | spark | 🎒 | 6.0 |

## Four more original companions

Cline uses Spool / 🧵, Devin uses Skater / 🛹, Junie uses Sunflower / 🌻 and Factory Droid uses Factory / 🏭. Their existing emoji are unchanged. These four kinds now have distinct drawings in the Character look. The 19 remaining emoji-only registry families still share Spark there and differ only in the Emoji look. Exact aliases and the unknown-kind fallback remain unchanged.

The four new SVG sources total 1820 B and gzip together to 578 B. They are checked at actual mask sizes 11 / 17 / 22 / 40 px in both themes. Skater gains six source units of body thickness (about one pixel at an 11 px mask). State, name, accent, crown and motion remain the consumer's.

## Six more original companions

Amp uses Megaphone / 📣, Auggie uses Robot palm / 🦾, Kiro uses Bell / 🔔, Mistral Vibe uses Drum / 🥁, Qoder uses Key / 🔑 and Pi uses Pie slice / 🥧. Mistral's emoji changes from saxophone to drum (Unicode 9.0), matching its reviewed drawing. The other five emoji stay the same. Their silhouettes were reviewed at actual 11 / 17 / 22 / 40 px in both themes; the megaphone has a separate mouth ring and sound lines, and the pie has a flat base and a visible filling layer.

These six SVG sources total 2944 B and gzip together to 773 B, independently of the application bundle. Nineteen emoji-only families still share Spark in the Character look. The default Logo look, aliases, names, accents, state/motion ownership and unknown-kind fallback remain unchanged.
