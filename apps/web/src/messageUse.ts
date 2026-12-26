// Which messages a piece of source can name (for the tests of the words: i18nDeadKeys.test.ts, partWords.test.ts).

/** Every word written out in it. */
export const namesIn = (source: string): Set<string> => new Set(source.match(/[\w-]+/g) ?? []);

/** The keys it builds from a fixed part: `team-role-${role}`, 'office-' + x. */
export function templatesIn(source: string): RegExp[] {
  const out: RegExp[] = [];
  const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  for (const m of source.matchAll(/`([^`]*\$\{[^`]*)`/g)) {
    const body = m[1] as string;
    const parts: string[] = [];
    let literal = '';
    let i = 0;
    let closed = true;
    while (i < body.length) {
      if (body[i] === '$' && body[i + 1] === '{') {
        let depth = 1;
        let k = i + 2;
        while (k < body.length && depth) {
          if (body[k] === '{') depth += 1;
          else if (body[k] === '}') depth -= 1;
          k += 1;
        }
        if (depth) { closed = false; break; }
        parts.push(literal);
        literal = '';
        i = k;
      } else {
        literal += body[i];
        i += 1;
      }
    }
    if (!closed) continue;
    parts.push(literal);
    if (!parts.some((p) => p.includes('-')) || !parts.some((p) => /[a-z]{2,}/i.test(p)) || parts.some((p) => /[^\w-]/.test(p))) continue;
    out.push(new RegExp(`^${parts.map(escape).join('[\\w-]+?')}$`));
  }
  for (const m of source.matchAll(/['"]([a-z][\w-]*-)['"]\s*\+/g)) out.push(new RegExp(`^${escape(m[1] as string)}[\\w-]+$`));
  return out;
}
