import { build } from "../apps/web/node_modules/vite/dist/node/index.js";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
const web = fileURLToPath(new URL("../apps/web/", import.meta.url));
const output = fileURLToPath(new URL("./dist/console/", import.meta.url));
const driver = readFileSync(new URL("./tour.ts", import.meta.url), "utf8");
// Only the Pages build adds a writer to the client's existing sample-data store.
// The shipped client and its session, routing and UI code stay untouched.
process.chdir(web);
let attached = false;
await build({
  base: "/console/",
  build: { outDir: output, emptyOutDir: true },
  plugins: [
    {
      name: "website-sample-data",
      enforce: "pre",
      transform(code, id) {
        if (id.endsWith("/src/demoWorkspace.ts"))
          return readFileSync(
            new URL("./workspace.ts", import.meta.url),
            "utf8",
          );
        if (id.endsWith("/src/terminal/source.ts"))
          return readFileSync(
            new URL("./terminal.ts", import.meta.url),
            "utf8",
          );
        if (id.endsWith("/src/net/kindIcons.ts"))
          return code + "\nbuiltIn.set('antigravity','/antigravity.svg')";
        if (!id.endsWith("/src/demoData.ts")) return;
        attached = true;
        return code + "\n" + driver;
      },
    },
  ],
});
if (!attached) throw Error("Missing client demo store");
const file = output + "index.html";
const html = readFileSync(file, "utf8")
  // The client's HTML plugins emit root-relative scripts after Vite applies base.
  .replace(/(src|href)="\/assets\//g, '$1="/console/assets/')
  .replace(/<link rel="manifest"[^>]+>/g, "");
for (const [, path] of html.matchAll(/(?:src|href)="(\/[^"]+)"/g)) {
  if (
    !path.startsWith("/console/") ||
    !existsSync(output + path.slice("/console/".length))
  )
    throw Error(`Missing demo asset: ${path}`);
}
writeFileSync(file, html);
