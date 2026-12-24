import { readFileSync } from 'node:fs';
import { afterEach, expect, it } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import { errorText, refusalWords } from './errorText';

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

// ADR-0060: a machine of an earlier version sends no `reason`, and its Resume none either: the plain words, whole.
it.each([['en', 'Stop it first', '4711'], ['tr', 'Önce durdurun', '4711']])('says what to do about an agent still running, with and without a reason (%s)', async (language, plain, pid) => {
  setLanguage(language);
  await languageReady();
  const old = errorText('agent.still_running', { agent_id: 'agent-2' });
  expect(old).toContain(plain);
  expect(old).toContain('agent-2');
  const renamed = errorText('agent.still_running', { agent_id: 'agent-2', reason: 'renamed', pid });
  expect(renamed).toContain(pid);
  expect(renamed).not.toContain(plain);
});

it('declines incomplete sentences, including a missing value in the middle', () => {
  setLanguage('en');
  expect(errorText('pair.limit')).toBeUndefined();
  expect(errorText('adapter.permission_unanswerable')).toBeUndefined();
  expect(errorText('workspace.unknown')).toBeUndefined();
  expect(errorText('pair.limit', { seconds: 12 })).toContain('12 seconds');
});

it('says a refusal the window has no words of its own for in the shared words, its parameters made visible (t-11979)', () => {
  setLanguage('en');
  const refusal = { code: 'device.trust_file_unreadable', params: { node_id: 'lap\u202etop', file: 'device-revocations' } };
  const words = refusalWords('approval-failed', 'approval-failed', refusal);
  expect(words).toContain('device-revocations');
  expect(words).not.toContain('\u202e');
  expect(words).toContain('lap\\u{202e}top');
  // Its own words win; and a code the shared words cannot say whole (a missing parameter) stays the general failure.
  expect(refusalWords('approval-ran-out', 'approval-failed', refusal)).toBe(t('approval-ran-out'));
  expect(refusalWords('approval-failed', 'approval-failed', { code: 'device.trust_file_unreadable', params: { file: 'device-revocations' } })).toBe(t('approval-failed'));
  expect(refusalWords('approval-failed', 'approval-failed', 'gone')).toBe(t('approval-failed'));
});

it.each(['en', 'tr'])('names the folder a confined start was refused at only when the machine says where (t-12416, %s)', async (language) => {
  setLanguage(language);
  await languageReady();
  const base = { kind: 'k', level: 'worktree', reason: 'label_failed' };
  const old = errorText('agent.sandbox_unavailable', base);
  expect(old).toBeTruthy();
  expect(old).not.toMatch(unresolved);
  const inside = errorText('agent.sandbox_unavailable', { ...base, where: 'inside', path: 'vendor\\locked' });
  expect(inside).toContain('vendor\\locked');
  expect(inside!.length).toBeGreaterThan(old!.length);
  const elsewhere = errorText('agent.sandbox_unavailable', { ...base, where: 'elsewhere', path: 'never-shown' });
  expect(elsewhere).not.toContain('never-shown');
  expect(elsewhere).not.toMatch(unresolved);
});
