// Which messages a piece of source can name (for the tests of the words: i18nDeadKeys.test.ts, partWords.test.ts).

/** Every word written out in it. */
export const namesIn = (source: string): Set<string> => new Set(source.match(/[\w-]+/g) ?? []);

/** The fixed parts of the template whose opening backtick is at `at`, and where it ends; a template inside its `${…}` is stepped over. */
function templateAt(source: string, at: number): { parts: string[]; end: number } | undefined {
  const parts: string[] = [];
  let literal = '';
  for (let i = at + 1; i < source.length; i += 1) {
    if (source[i] === '`') return { parts: [...parts, literal], end: i };
    if (source[i] !== '$' || source[i + 1] !== '{') { literal += source[i]; continue; }
    parts.push(literal);
    literal = '';
    let depth = 1;
    for (i += 2; i < source.length; i += 1) {
      if (source[i] === '{') depth += 1;
      else if (source[i] === '}' && --depth === 0) break;
      else if (source[i] === '`') {
        const inner = templateAt(source, i);
        if (!inner) return undefined;
        i = inner.end;
      }
    }
  }
  return undefined;
}

/** The keys it builds from a fixed part: `team-role-${role}`, 'office-' + x; also a template inside another one. Every backtick is tried as
 *  an opening one: what stands between two templates is code, which no key looks like. */
export function templatesIn(source: string): RegExp[] {
  const out: RegExp[] = [];
  const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  for (const m of source.matchAll(/`[\w-]*\$\{/g)) {
    const parts = templateAt(source, m.index)?.parts;
    if (!parts || !parts.some((p) => p.includes('-')) || !parts.some((p) => /[a-z]{2,}/i.test(p)) || parts.some((p) => /[^\w-]/.test(p))) continue;
    out.push(new RegExp(`^${parts.map(escape).join('[\\w-]+?')}$`));
  }
  for (const m of source.matchAll(/['"]([a-z][\w-]*-)['"]\s*\+/g)) out.push(new RegExp(`^${escape(m[1] as string)}[\\w-]+$`));
  return out;
}
