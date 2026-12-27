// Sample files for the web client's own Changes and Files views.
let file = "cart";
const code = {
  cart: [
    "priceInCents(total: number)",
    "total * 100",
    "Math.round(total * 100)",
  ],
  shipping: [
    "orderTotal(subtotal: number, shipping: number)",
    "subtotal",
    "subtotal + shipping",
  ],
  search: [
    "restoreFilter(params: URLSearchParams)",
    "null",
    'params.get("filter")',
  ],
};
window.addEventListener("tour", (e: CustomEvent) => {
  if (e.detail.frame) file = e.detail.frame.file;
});
const source = () => {
  const [fn, before, after] = code[file];
  const path = "src/" + file + ".ts";
  return {
    path,
    text: `export function ${fn} {\n  return ${after}\n}\n`,
    diff: `diff --git a/${path} b/${path}
--- a/${path}
+++ b/${path}
@@ -1,3 +1,3 @@
 export function ${fn} {
-  return ${before}
+  return ${after}
 }
`,
  };
};
export async function demoDiff(path = "") {
  const snapshot = source();
  return !path || path === snapshot.path ? { diff: snapshot.diff } : "";
}
export const demoFiles = {
  async list(dir: string) {
    if (!dir) return [{ name: "src", isDir: true, size: 0 }];
    return dir === "src"
      ? [{ name: file + ".ts", isDir: false, size: source().text.length }]
      : [];
  },
  async read(path: string) {
    const snapshot = source();
    if (path !== snapshot.path) throw Error("not found");
    return new TextEncoder().encode(snapshot.text);
  },
};
