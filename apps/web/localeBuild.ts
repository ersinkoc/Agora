// Build-time policy only. The tiny agent-choice pair stays raw: its shared-ID proxy was larger. So do the error words: the English ones lie
// in the window's chunk, and the Turkish words, which the sign-in waits for, took the whole window along for their IDs (t-19525).
export const SHARED_ID_FILES = new Set(['web', 'reach-proxy', 'device', 'office', 'audit', 'card-design', 'flow-setup']);

// Fluent comments begin in column one. Preserve the file header (the locale identity used by check-web-size),
// line boundaries and every indented continuation, including literal hashes in messages.
export function runtimeLocale(source: string): string {
  return source.replace(/^#[^\r\n]*/gm, (line, offset: number) => offset === 0 ? line : '');
}

// Both languages have the same message ids. Put them in the English module once,
// and line up each translation's values with them at build time.
export function localeModule(source: string, english?: { path: string; source: string }): string {
  const entries = (text: string) => {
    const parts = runtimeLocale(text).replace(/\r\n/g, '\n').split(/^(-?[a-zA-Z][\w-]*) *= */m);
    const values = new Map<string, string>();
    for (let i = 1; i < parts.length; i += 2) {
      const id = parts[i]!;
      if (values.has(id)) throw new Error(`Duplicate message ${id}`);
      values.set(id, parts[i + 1]!.replace(/\n+$/, ''));
    }
    return values;
  };
  const values = entries(source);
  const keys = [...(english ? entries(english.source) : values).keys()];
  if (keys.length !== values.size || keys.some(k => !values.has(k))) {
    return `export default ${JSON.stringify(runtimeLocale(source))};`;
  }
  const header = source.startsWith('#') ? source.split(/\r?\n/, 1)[0]! + '\n' : '';
  const ids = english
    ? `import { ids } from ${JSON.stringify(english.path)};`
    : `export const ids = ${JSON.stringify(keys.join(' '))}.split(' ');`;
  const texts = keys.map(k => values.get(k)!);
  return `${ids}
    export default ${JSON.stringify(header)} + ${JSON.stringify(texts)}.map((v,i) => ids[i] + ' = ' + v).join('\\n');`;
}
