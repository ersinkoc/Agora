import { readFileSync } from 'node:fs';
import { afterEach, expect, it } from 'vitest';
import { languageReady, setLanguage } from '../i18n';
import { errorText } from './errorText';

// The Rust parity test ties this table to ErrorCode::ALL. Exercise the window's actual Fluent path too.
const table = readFileSync('../../docs/specs/error-codes.md', 'utf8');
const errors = [...table.matchAll(/^\| `([a-z0-9._-]+)` \|([^|]*)\|/gm)];
const incomplete: Record<string, string>[] = [{}, { node_id: 'laptop', agent_id: 'Ada' }];
const unresolved = /\{\s*\$|\b(?:undefined|NaN)\b|\u0001/;
afterEach(() => setLanguage('en'));

it.each(['en', 'tr'])('renders every documented error in %s, even when Activity lacks parameters', async (language) => {
  setLanguage(language);
  await languageReady();
  expect(errors.length).toBeGreaterThan(0);
  for (const [, code, names] of errors) {
    const params = Object.fromEntries([...names!.split('(optional')[0]!.matchAll(/`(\w+)`/g)].map(([, name]) => [name!, 'example']));
    const full = errorText(code!, params);
    expect(full, code).toBeTruthy();
    expect(full, code).not.toMatch(unresolved);
    expect(full, code).not.toBe(code);
    for (const partial of incomplete) {
      const text = errorText(code!, partial);
      if (text !== undefined) expect(text, code).not.toMatch(unresolved);
    }
  }
});

it('declines incomplete sentences, including a missing value in the middle', () => {
  setLanguage('en');
  expect(errorText('pair.limit')).toBeUndefined();
  expect(errorText('adapter.permission_unanswerable')).toBeUndefined();
  expect(errorText('workspace.unknown')).toBeUndefined();
  expect(errorText('pair.limit', { seconds: 12 })).toContain('12 seconds');
});
