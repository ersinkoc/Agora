# Live Office (Three.js) Visual Quality Plan — t-5506

**Date:** 2026-12-10  
**Author:** agent-216 (`blackview`)  
**Scope:** `apps/web/src/office/` (`scene.ts`, `scenery.ts`, `campus.ts`, `avatar.ts`, `avatarMotion.ts`, `contactShadows.ts`, `office.css`)  
**Baseline commit:** `f9d6b2f91`

---

## 1. Visual Critique of Current Live Office

Inspected in both themes (`docs/ux/screens/office-states-campus-{dark,light}.png`, `office-states-floor-dark.png`, `office-states-agent-light.png`) and verified against `scene.ts`, `scenery.ts`, `campus.ts`, and `avatar.ts`:

1. **Lighting & Atmosphere:** `WebGLRenderer` runs with `NoToneMapping`, no environment map (`PMREMGenerator` / `RoomEnvironment`), and no sky/horizon backdrop (`surface-0` solid void). In light mode (`office-states-campus-light.png`), the campus reads flat grey-on-grey because `HemisphereLight` + two `DirectionalLight`s lack warm/cool contrast, specular IBL reflections, and tone-mapped highlights.
2. **Shadows:** `renderer.shadowMap` is disabled; buildings and furniture cast only static flat `b.shade(...)` rectangles (`scenery.ts`). Roof parapets, trees, desks, and avatars do not cast real directional shadows onto the plaza or floor.
3. **Materials:** `Blocks` (`scenery.ts`) batches almost every opaque mesh into a single `MeshStandardMaterial({ roughness: 0.85 })`, and glass uses an unlit `MeshBasicMaterial({ opacity: 0.17 })`. Plaster walls, timber desks, brushed-metal lamp posts, and glossy monitor screens all share the exact same matte clay response.
4. **Building Silhouettes & Offline/Work Readability:** Campus buildings are open-top trays with minimal corner detail (`campus.ts`). Offline buildings (`Workshop`) rely on a flat black padlock decal rather than architectural dimming + shuttered bays. Window bays do not visibly brighten when agents on that floor are working.
5. **Camera & Anti-Aliasing:** `OrbitControls` has no `enableDamping` (snapping stiffly on drag/zoom), camera focus transitions lack cubic easing, and `pixelRatio` is capped at `1.5` on desktop.
6. **Avatars & State at a Distance:** `needs-you` relies on a flat unlit torus halo (`avatar.ts`) and `working` vs `idle` is subtle from campus height without reading HTML labels.
7. **Labels & Ground Scenery:** Plaza pavers are uniform colour; trees are single-sphere lollipops; labels on dense floors can stack/overlap (`+2` badge) without a clear desk/head anchor dot.

---

## 2. Performance Budget (ADR-0022 & `docs/design/performance.md`)

| Target | Budget | Notes |
| --- | --- | --- |
| **Desktop (`blackview` iGPU, 1440×900)** | ≤ 8 ms/frame (120 Hz headroom) / ≤ 16.6 ms (60 fps) | `≤ 80` draw calls, `≤ 60k` triangles |
| **Phone (`390×844`, DPR ≤ 1.5)** | ≤ 16.6 ms/frame (60 fps) | Shadow map `512×512` (or off on low-tier), DPR capped at `1.5` |
| **Idle loop invariant** | **0 ms / 0 RAF** when nothing moves | `OrbitControls` damping must settle and stop `raf` below velocity epsilon; `shadowMap.autoUpdate = false` |
| **Pure render invariant** | Render never mutates domain state; detection never reads viewport | All material/geometry work stays inside `apps/web/src/office/` |

---

## 3. Ranked Improvements (Impact vs. Cost)

| # | Change | Files | Visual Impact | Perf Cost (iGPU / Phone) |
| --- | --- | --- | --- | --- |
| **1** | **ACES Filmic Tone Mapping + Cached `RoomEnvironment` IBL + 3-Point Key/Fill/Rim Rig** | `scene.ts` | High: eliminates light-mode grey washout, adds crisp highlights and warm/cool separation | +0.3 ms/frame GPU, 0 draw calls (PMREM baked once on init, ~2 ms) |
| **2** | **PBR Material Buckets (`matte`, `satin`, `metal`, `screen`, `glass`)** | `scenery.ts` | High: distinguishes matte walls, satin desks/avatars, brushed metal poles/stands, and reflective glass | +4 draw calls (still instanced via `Blocks`), +0.2 ms/frame |
| **3** | **Real Soft Sun Shadows (`PCFSoftShadowMap`, `autoUpdate = false`)** | `scene.ts`, `scenery.ts` | High: architectural depth from roofs, trees, desks, and avatars onto plaza/floors | +0.8 ms/frame when dirty (`1024²` desktop / `512²` phone), 0 ms when idle |
| **4** | **Damped `OrbitControls` + Smooth Cubic Camera Focus Easing + DPR 2.0 Desktop** | `scene.ts` | High: fluid camera feel, sharper edges on HiDPI displays | 0 idle cost (loop sleeps once damping velocity `< 1e-4`), +0.4 ms on active drag |
| **5** | **Lit Work Windows, Rooftop Parapet/Skylight Silhouettes & Architectural Offline State** | `campus.ts`, `scenery.ts` | High: working vs offline vs needs-you reads at campus distance without labels | +10–15% triangles on building shells (~+4k tris), 0 extra draw calls (instanced) |
| **6** | **Readable Avatar & Desk State Cues (Monitor Glow, Working Typing Cadence, Dual-Ring `needs-you` Beacon)** | `avatar.ts`, `avatarMotion.ts`, `workstation.ts`, `scenery.ts` | High: instant state recognition up close and from floor view | +0.2 ms/frame only for active/pulsing figures |
| **7** | **Subtle Sky/Horizon Backdrop Dome (Theme-Aware Day/Night)** | `scene.ts` | Medium-High: grounds the campus in daylight sky / twilight night instead of a flat void | 1 draw call, ~200 tris, <0.1 ms/frame |
| **8** | **Multi-Tone Plaza Pavers + Layered Tree Crowns & Courtyard Shrubs** | `campus.ts`, `scenery.ts` | Medium: breaks up flat grey plaza slab and lollipop trees | +0.1 ms/frame, 0 extra draw calls (instanced `setColorAt`) |
| **9** | **Label Glass Backing, Contrast Rim & Anchor Dot** | `office.css`, `scene.ts` | Medium: crisper legibility over bright/dark 3D geometry | CSS-only (`backdrop-filter: blur(6px)`), negligible |
| **10** | **Optional Subtle Bloom/Highlight Pass (Desktop Only, Gated by Budget)** | `scene.ts` | Low-Medium: soft glow on `needs-you` beacons & lanterns; skip on phone/reduced-motion | +1.2–2.0 ms/frame (defer unless frame budget stays < 8 ms after #1–#9) |

---

## 4. Recommended Rollout (One Push Each, After `v0.3.65` Tag)

1. **Step A (Quick UI fix + Lighting & IBL + Tone Mapping + Camera Damping):** Fix `t-5849` narrow-row nit (`Explorer.tsx`: drop `effort` before truncating `model` when `LimitChip` is present), then land **#1 + #4 + #7** in `scene.ts` with before/after shots and frame-time benchmark.
2. **Step B (PBR Material Buckets + Soft Sun Shadows):** Land **#2 + #3** in `scenery.ts` / `scene.ts` with before/after shots and frame-time benchmark.
3. **Step C (Building Silhouettes, Lit Windows, Scenery & Avatar State Cues):** Land **#5 + #6 + #8 + #9** in `campus.ts`, `avatar.ts`, `scenery.ts`, `office.css` with before/after shots, Docker visual baselines, and frame-time benchmark.
