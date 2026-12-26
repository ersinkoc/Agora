// For tests: the window's styles as one text. design/app.css is a list of imports, a file a part; this puts each part where its import
// stands, so a test reads every rule in its order of effect (a part's `../fonts/` reads `./fonts/`, as seen from here). Nothing the window loads.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const file = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8').replace(/\r\n/g, '\n');

export const readStyles = (): string => file('./app.css').replace(/^@import '(\.\/parts\/[\w-]+\.css)';$/gm, (_, path: string) => file(path).replaceAll("url('../", "url('./"));

/** Every rule for a finger, whichever part it stands in, and the styles without them. */
export function touchRules(css: string): { coarse: string; rest: string } {
  const blocks = /@media \(pointer: coarse\) \{([\s\S]*?)\n\}/g;
  return { coarse: [...css.matchAll(blocks)].map((m) => m[1]).join('\n'), rest: css.replace(blocks, '') };
}
