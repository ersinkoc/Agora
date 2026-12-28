# Agent identity artwork (t-16383, part of t-16284)

This module contains data only: six original SVG masks, Unicode fallbacks and reviewed kind aliases. It has no React, preference,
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
The silhouettes follow the [original artwork](../../../../docs/ux/mockups/2026-12-agent-characters/README.md), with small-size
refinements: Pilot has a taller helmet, Orb a wider saucer and Console a monitor stand. Eye and mouth openings stay transparent.
The Pilot, Console and unknown-kind emoji candidates use single Unicode characters (fox, puzzle piece and blue diamond); actual
colour emoji rendering remains platform dependent. The static SVG comparison shows monochrome emoji outlines, not browser font output.

The containing AgentAvatar still owns accessible names, needs-you dots and leader crowns. StateAvatar still owns its state ring.
The data has no state or motion: any working animation belongs to the consumer, follows its live/quiet/away state and stops for
reduced motion. Do not mount a permanently animated image for an idle or disconnected agent.

Unknown, missing and custom kind IDs use Spark. Aliases are exact; prototype property names cannot select an unrelated record.
Returned records, the catalog and its ID list are frozen and reused, so lookup creates no SVG string or object for each avatar.

These reviewed family aliases stay separate from the provider-logo lookup. `net/kindIcons.ts` imports registry metadata and eager
asset globs, which would add unrelated runtime dependencies to this small lazy data module. A provider logo also is not always an
agent family: Antigravity and Gemini share a logo today, while their kind IDs remain distinct. A future shared metadata-only alias
table can unify the overlapping names without importing the logo resolver; custom or newly registered tools safely keep Spark.

`catalog.test.ts` checks aliases/fallbacks, immutable identity, decoded SVG XML and allowed element/attribute names, neutral fills,
size, absence of scripts/resources/IDs/animation, and the lazy loader contract. The integration owner must still verify the actual
application chunk graph, app sizing, visual states and reachability before the feature ships.
