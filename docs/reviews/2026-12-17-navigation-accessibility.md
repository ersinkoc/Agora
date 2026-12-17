# Navigation at high contrast and zoom, 17 December 2026

The t-10062 sweep used a local signed-in Home page in Linux Chromium and
WebKit. English and Turkish, three media configurations and ten viewport
sizes produced 120 captures per pass.

| Check | Result |
| --- | --- |
| Forced colors with increased contrast | Chromium mapped the selected phone tab and its neighbors to the same colors. The desktop icon bar also lost the tint. A line now marks the current page independently of the focus outline. |
| Increased contrast alone | The same line appears in the light theme. The ordinary dark theme retains its existing styling. |
| Reduced motion | Enabled in every configuration. Home had no running animation longer than 1 ms at the 160 ms sample. This sample excludes transient motion earlier in page load. |
| Layout at twice the zoom | At 180 and 195 CSS px the last tabs extended past the right edge. All five now fit across multiple rows and retain 44 px targets. |

The starting sizes were 1280 × 800, 1024 × 800, 800 × 720, 390 × 844 and
360 × 740. The reflow check halved both dimensions to model 200% page
zoom. Separately, Chromium page scale 2 kept the original layout widths
and halved the visual viewport, as with pinch zoom. The narrow layout fix
applies when the layout viewport itself shrinks.

Both engines matched the emulated media queries. WebKit retained author
colors in the forced colors run. Chromium showed the system palette.
Native high contrast themes and physical touch devices remain unverified.

[The navigation regression](../../scripts/e2e-nav-access.mjs) checks the
marker, tab count, minimum phone target size and containment. Its 800 × 600
case also exercises desktop navigation with only icons.
