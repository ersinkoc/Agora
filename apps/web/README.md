# Web client

Primary client (ADR-0005). Framework: ADR-0017. Built assets are embedded into the hub binary.

```
npm ci
npm run dev        # Vite dev server; #/gallery shows every component in both themes
npm run typecheck && npm test && npm run build
npm run gen        # TypeScript types from schema/ into src/gen (not committed)
```

Vitest keeps transformed modules in `node_modules/.vitest-cache-by-days/`, in two-day UTC periods. A run keeps its current and previous
period and tries to remove earlier numeric directories before starting. Future periods, unknown names and links stay. The repository
uses `vitest run`; restart a watch server before leaving it open for two days. `--fsModuleCachePath` and `VITEST_FS_MODULE_CACHE_PATH`
keep a caller's own directory and cleanup policy.
The earlier `node_modules/.vitest-cache` is left alone. With every test process stopped, it can be cleared once with
`npx vitest --clearCache --fsModuleCachePath node_modules/.vitest-cache`.

- `src/design/tokens.css`: design tokens (colors for both themes, type scale, spacing, radius, motion). Components use
  only these variables.
- `src/components/`: pure components that render a view model (`src/model.ts`); `src/screens.tsx`: Home and the gallery.
- Text comes only from `locales/<lang>/` through `src/i18n.ts`: `web.ftl` for the window, `errors.ftl` for error codes, and a file of its own for
  a part that brings its words with its code (`device.ftl`: the page of one machine, with Keyboard and Shared with agents; `office.ftl`: the
  3D Office; `audit.ftl`: the Activity log; `flow-setup.ftl`: Set up a flow; `card-design.ftl`: the card design dialogs; `reach-proxy.ftl`). A test fails when a key is missing or is in the wrong file.
- `src/terminal/`: the renderer interface (xterm.js behind it, lazy-loaded), terminal frame decoding, and a demo source.
- The demo data in `src/fixtures.ts` stands in until the hub connection feeds the store.
