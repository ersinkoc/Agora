// t-18968: a project id's fold is remembered; the answer is the same the first time, the second, and after the memory began anew.
import { expect, it, vi } from 'vitest';

const asked = vi.hoisted(() => ({ times: 0 }));
vi.mock('./projectSpelling', async (original) => {
  const real = await original<typeof import('./projectSpelling')>();
  return { ...real, foldProjectSpelling: (id: string) => { asked.times++; return real.foldProjectSpelling(id); } };
});
import knownMoves from '../../../../fixtures/project-moves.json';
import { foldProjectId, REMEMBERED_IDS } from './projectIds';
import { foldProjectSpelling } from './projectSpelling';
import { forgetSession } from './sessionMemory';
import { foldProjectId as spelling, sameProject } from '../terminal/typingGrant';

const [from] = Object.keys(knownMoves) as [string];
const CASES: [string, string][] = [
  ['github.com/Someone/Thing.git#abc', 'github.com/someone/thing#abc'],
  ['github.com/someone/thing#abc', 'github.com/someone/thing#abc'],
  ['git.example/Someone/Thing#abc', 'git.example/Someone/Thing#abc'],
  ['local-folder', 'local-folder'],
  ['', ''],
  [`${from}#abc`, `${(() => { let to = from; while ((knownMoves as Record<string, string>)[to]) to = (knownMoves as Record<string, string>)[to]!; return to; })()}#abc`],
];

it('answers the same again without working it out again', () => {
  for (const [id, folded] of CASES) expect(foldProjectId(id)).toBe(folded);
  asked.times = 0;
  for (const [id, folded] of CASES) expect(foldProjectId(id)).toBe(folded);
  expect(asked.times).toBe(0);
});
it('begins anew after many ids, with the same answers', () => {
  for (let i = 0; i <= REMEMBERED_IDS; i++) foldProjectId(`github.com/Many/Of-${i}#abc`);
  asked.times = 0;
  for (const [id, folded] of CASES) expect(foldProjectId(id)).toBe(folded);
  expect(asked.times).toBe(CASES.length);
});
it.each(['end', 'start'] as const)('a session that ends or begins leaves no project name behind (%s)', (when) => {
  foldProjectId('github.com/Person/Secret#abc');
  asked.times = 0; foldProjectId('github.com/Person/Secret#abc'); expect(asked.times).toBe(0);
  forgetSession(when);
  foldProjectId('github.com/Person/Secret#abc'); expect(asked.times).toBe(1);
});
it('a repository\'s old and new name are one project in either order, and the spelling alone keeps them apart', () => {
  const old = `${from}#abc`, now = foldProjectId(old);
  expect(now).not.toBe(old);
  const forget = () => { for (let i = 0; i <= REMEMBERED_IDS; i++) foldProjectId(`x${i}`); };
  for (const [a, b] of [[old, now], [now, old]] as const) {
    forget();
    for (let again = 0; again < 2; again++) {
      expect(sameProject(a, b)).toBe(true);
      expect(sameProject(a, `${b}d`)).toBe(false);
      expect(spelling(old)).toBe(foldProjectSpelling(old));
      expect(spelling(old)).not.toBe(spelling(now));
    }
  }
});
it('two projects are one only as before', () => {
  for (let again = 0; again < 2; again++) {
    expect(sameProject('github.com/A/B.git#1', 'github.com/a/b#1')).toBe(true);
    expect(sameProject('github.com/a/b#1', 'github.com/a/b#2')).toBe(false);
    expect(sameProject('git.example/A/b#1', 'git.example/a/b#1')).toBe(false);
  }
});
