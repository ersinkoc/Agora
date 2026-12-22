import { afterEach, expect, it, vi } from 'vitest';
import { answerLost, newRequestKey } from './requestKey';

afterEach(() => vi.unstubAllGlobals());

it('makes a key of its own for each request, on a page that is not secure too', () => {
  expect(newRequestKey()).not.toBe(newRequestKey());
  const real = globalThis.crypto;
  vi.stubGlobal('crypto', { getRandomValues: (a: Uint8Array) => real.getRandomValues(a as Uint8Array<ArrayBuffer>) });
  const [a, b] = [newRequestKey(), newRequestKey()];
  expect(a).toMatch(/^[0-9a-f]{32}$/);
  expect(a).not.toBe(b);
});

it('takes a lost link and a machine that did not answer in time as unanswered, and no answer of the machine', () => {
  expect(answerLost({ code: 'node.offline', unanswered: true })).toBe(true);
  expect(answerLost({ code: 'node.timeout' })).toBe(true);
  expect(answerLost({ code: 'node.offline' })).toBe(false);
  expect(answerLost({ code: 'approval.grant_required' })).toBe(false);
});
