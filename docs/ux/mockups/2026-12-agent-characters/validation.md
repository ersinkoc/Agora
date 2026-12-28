# Character preview checks, 2026-12-28

Windows / AERO, headless Chrome, a single local page opened through `file:`. No app server, real agent or external account was
started, and no performance measurement was taken. [validation.json](validation.json) records the browser version and passing checks.

- Six character buttons and 30 named agents render. Each silhouette is shown at exactly 16, 24 and 40 CSS pixels.
- All six selections update the hero and download links. All five state controls and all three display modes work. The three
  context examples update together; conversation author identity has no state ring. Vendored provider images load from disk.
- Activating a character with the keyboard preserves focus on the selected button after redraw.
- The motion checkbox stops the ring. Changing the OS reduced-motion preference stops both ring and character animation and
  disables the motion checkbox; the exported working SVG also stops and resumes when that preference changes.
- Twelve distributable SVG files are below 1 KB each (static 480–589 bytes, working 670–779 bytes), with no script, embedded
  bitmap, font or external URL. Their canvases are transparent; the first generated concept is reference art with glow.
- Both themes at desktop width 1440 and phone width 390 have no horizontal overflow. Browser reports no uncaught error or
  failed local asset request. This is a layout/control check, not a usability study or a live-fleet rendering benchmark.

| Width | Dark | Light |
| --- | --- | --- |
| 1440 | [Desktop](preview-1440-dark.webp) | [Desktop](preview-1440-light.webp) |
| 390 | [Phone](preview-390-dark.webp) | [Phone](preview-390-light.webp) |

Run the check with an existing Playwright installation, for example in PowerShell:

```powershell
$env:PW_MODULE = 'C:/path/to/node_modules/playwright-core'
$env:SHARP_MODULE = 'C:/path/to/node_modules/sharp'
$env:CHROME = 'C:/Program Files/Google/Chrome/Application/chrome.exe'
node docs/ux/mockups/2026-12-agent-characters/check-preview.mjs
```

The check regenerates four compressed WebP screenshots and the validation receipt, using an existing Playwright and Sharp tool
installation. The SVG builder uses only Node built-ins; neither tool was added to project dependencies. Live web typechecking,
application reachability and Rust checks are outside this docs-only change's scope. `scripts/check-docs.sh` passed on Windows.
