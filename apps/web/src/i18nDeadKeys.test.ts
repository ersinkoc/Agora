import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

// t-12101: a message of web.ftl that no code can name is dead weight in every window (both locales ship in the bundle). Each one is
// named literally somewhere in the window's code, by another message, or by a shipped manifest's label (ADR-0059), or it matches a
// key the code builds from a template (`team-role-${role}`): a template's fixed parts must hold a word, so `${a}-${b}` matches nothing.
// This cannot prove a message reachable (a template's value may never be one), but a message nothing can name at all fails here.
// Removing a place's last use of a message removes the message too, in every locale.

const ROOT = '../..';

function files(dir: string, keep: (path: string) => boolean): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (name === 'gen' || name === 'node_modules') return [];
    return statSync(path).isDirectory() ? files(path, keep) : keep(path) ? [path] : [];
  });
}

const code = (path: string) => /\.(tsx?|mjs|js)$/.test(path) && !/\.test\.tsx?$/.test(path) && !path.endsWith('testSetup.ts');

function templates(source: string): RegExp[] {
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

it('names every message of web.ftl somewhere a window can show it', () => {
  const ftl = readFileSync(`${ROOT}/locales/en/web.ftl`, 'utf8');
  const ids = [...ftl.matchAll(/^(-?[a-zA-Z][\w-]*) *=/gm)].map((m) => m[1] as string);
  expect(ids.length).toBeGreaterThan(1000);
  const sources = [...files('src', code), ...files('plugins', code)].map((path) => readFileSync(path, 'utf8'));
  const labels = files(`${ROOT}/manifests`, (path) => path.endsWith('.toml'))
    .flatMap((path) => [...readFileSync(path, 'utf8').matchAll(/^label = "([\w-]+)"/gm)].map((m) => m[1] as string));
  const named = new Set<string>(labels);
  for (const s of sources) for (const word of s.match(/[\w-]+/g) ?? []) named.add(word);
  // A message's value or attribute that names another message or term: `{ other-id }`, `{ -term }`.
  for (const m of ftl.matchAll(/\{\s*(-?[a-zA-Z][\w-]*)\s*[}.(]/g)) named.add(m[1] as string);
  const built = sources.flatMap(templates);
  const dead = ids.filter((id) => !named.has(id) && !built.some((re) => re.test(id)));
  expect(dead).toEqual([]);
}, 60_000); // Reading source files takes 0.2-0.3 s on WHITE normally, but reached 30 s under disk load.
