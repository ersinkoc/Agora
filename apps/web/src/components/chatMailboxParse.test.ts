import { describe, expect, it } from 'vitest';
import type { MessageModel } from '../net/view';
import { foldActivityPairs, groupPatchParts, matchesMailboxSearch, parseMailboxMessage, previewLine, tokenizeInline } from './chatMailboxParse';

const msg = (body: string, overrides: Partial<MessageModel> = {}): MessageModel => ({
  from: 'agent-216',
  fromId: 'a1',
  to: '#project',
  atMs: 1_700_000_000_000,
  crossMachine: false,
  body,
  ...overrides,
});

it('does not let a longer commit hash match a shorter extracted hash', () => {
  const p = parseMailboxMessage(msg('[#project] **94ae49d1d is on main**: t-5993 Team chat mailbox.'));
  expect(p.hashes).toEqual(['94ae49d1d']);
  expect(matchesMailboxSearch(p, '94ae49d1d')).toBe(true);
  expect(matchesMailboxSearch(p, '94ae49d')).toBe(true);
  const longer = '94ae49d1d0000000000000000000000000000000';
  expect(longer).toHaveLength(40);
  expect(matchesMailboxSearch(p, longer)).toBe(false);
});

describe('chatMailboxParse', () => {
  it('extracts commit hashes (including inside bold), task ids, file paths, and agent ids', () => {
    const m = msg('[#project] **327ba7057 is on main**: t-5967 in apps/web/src/App.tsx by blackview/agent-216');
    const p = parseMailboxMessage(m);
    expect(p.channel).toBe('#project');
    expect(p.hashes).toEqual(['327ba7057']);
    expect(p.tasks).toEqual(['t-5967']);
    expect(p.paths).toEqual(['apps/web/src/App.tsx']);
    expect(parseMailboxMessage(m)).toBe(p); // memoized
  });

  it('collapses PIECE base64 patch parts into a single attachment card', () => {
    const m = msg([
      'Patch for t-5993',
      '--- PIECE chat.patch BEGIN (part 1/2) ---',
      'sha256: 9f84c2e1ab09d3f4',
      'H4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0',
      '--- PIECE chat.patch END ---',
      'Please review.',
    ].join('\n'));
    const p = parseMailboxMessage(m);
    expect(p.attachments).toHaveLength(1);
    expect(p.attachments[0]?.name).toBe('chat.patch');
    expect(p.attachments[0]?.part).toBe('part 1/2');
    expect(p.attachments[0]?.sha).toBe('9f84c2e1ab09');
    expect(p.blocks.every((b) => b.kind !== 'paragraph' || !b.tokens.some((t) => t.kind === 'text' && t.text.includes('H4sI')))).toBe(true);
  });

  it('detects and folds Activity start/done pairs with duration', () => {
    const start = msg('[#project] agent-225: starting a cargo run on blackview (~5 min)', { atMs: 1_000_000 });
    const done = msg('[#project] agent-225: done. cargo run on blackview ended.', { atMs: 1_360_000 });
    expect(parseMailboxMessage(start).isActivity).toBe(true);
    expect(parseMailboxMessage(start).activityKind).toBe('start');
    expect(parseMailboxMessage(done).isActivity).toBe(true);
    expect(parseMailboxMessage(done).activityKind).toBe('done');

    const folded = foldActivityPairs([done, start]);
    expect(folded).toHaveLength(1);
    expect(folded[0]?.m).toBe(done);
    expect(folded[0]?.durationMs).toBe(360_000);
  });

  it('groups multi-part PIECE attachments across messages and strips repeated subject line from blocks', () => {
    const m1 = msg([
      'Patch for t-5993 review (part 1/2)',
      '--- PIECE chat-place.patch BEGIN (part 1/2) ---',
      'sha256: 9f84c2e1ab09d3f4',
      'H4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0',
      '--- PIECE chat-place.patch END ---',
      'Please review.',
    ].join('\n'));
    const m2 = msg([
      'Patch for t-5993 review (part 2/2)',
      '--- PIECE chat-place.patch BEGIN (part 2/2) ---',
      'sha256: 4b71d0a8ef12c900',
      'H4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0',
      '--- PIECE chat-place.patch END ---',
      'Both parts attached.',
    ].join('\n'), { atMs: 1_700_000_060_000 });
    const p1 = parseMailboxMessage(m1);
    expect(p1.subject).toBe('Patch for t-5993 review (part 1/2)');
    expect(p1.blocks).toHaveLength(1);
    expect(p1.blocks[0]?.kind).toBe('paragraph');
    const grouped = groupPatchParts(p1.attachments, [m1, m2]);
    expect(grouped).toHaveLength(1);
    expect(grouped[0]?.name).toBe('chat-place.patch');
    expect(grouped[0]?.partCount).toBe(2);
    expect(grouped[0]?.partTotal).toBe(2);
  });

  it('matches task ids and commit hashes cleanly in search and folds real #project traffic', () => {
    const post = parseMailboxMessage(msg('[#project] **94ae49d1d is on main**: t-5993 Team chat mailbox.'));
    expect(matchesMailboxSearch(post, 't-5993')).toBe(true);
    expect(matchesMailboxSearch(post, 't-599')).toBe(false);
    expect(matchesMailboxSearch(post, '94ae49d')).toBe(true);
    expect(matchesMailboxSearch(post, '94ae49d1d mailbox')).toBe(true);

    const perfStart = msg('[#project] agent-231: perf window on blackview now (pgrep 0): t-5963 ~1 min.', { from: 'blackview/agent-231', atMs: 1_000_000 });
    const perfDone = msg('[#project] agent-231: done. Perf window on blackview is clear.', { from: 'blackview/agent-231', atMs: 1_050_000 });
    const stepStart = msg('[#project] agent-225: the schema check on 784cb29d9 is done (green). Continuing on blackview, I\'ll post "done".', { from: 'blackview/agent-225', atMs: 2_000_000 });
    expect(parseMailboxMessage(perfStart).activityKind).toBe('start');
    expect(parseMailboxMessage(perfDone).activityKind).toBe('done');
    expect(parseMailboxMessage(stepStart).activityKind).toBe('start');

    const folded = foldActivityPairs([perfDone, perfStart]);
    expect(folded).toHaveLength(1);
    expect(folded[0]?.durationMs).toBe(50_000);
  });

  it('gives a row a preview line only when the message says more than its subject (t-6063)', () => {
    const at = (body: string): MessageModel => ({ from: 'a', to: 'b', atMs: 1, crossMachine: false, body });
    expect(previewLine(parseMailboxMessage(at('The login form is merged. Can you check it?')))).toBeUndefined();
    expect(previewLine(parseMailboxMessage(at('Done.\nThe tests pass on **the build server**.')))).toBe('The tests pass on the build server.');
    // A long first line cut at its first sentence keeps the rest for the preview.
    const long = 'The login form is merged and deployed. Please check the focus ring on the new button in both themes before the release today.';
    const p = parseMailboxMessage(at(long));
    expect(p.subject).toBe('The login form is merged and deployed.');
    expect(previewLine(p)).toBe('Please check the focus ring on the new button in both themes before the release today.');
  });
});

// t-10952: a task chip stands where the number is a word of its own, at any length, never inside a name or a path.
describe('tokenizeInline task numbers', () => {
  const chips = (text: string) => tokenizeInline(text).filter((tok) => tok.kind === 'chip').map((tok) => tok.kind === 'chip' && tok.value);
  it('chips a number standing as a word, short or long, and leaves one inside a name or a path as text', () => {
    expect(chips('Start with t-12, then t-1797656984306001.')).toEqual(['t-12', 't-1797656984306001']);
    expect(chips('see t-12.md, src/t-12, t-12-old and t-12_x')).toEqual([]);
  });
});
