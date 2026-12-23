import { describe, expect, it } from 'vitest';
import type { MessageModel } from '../net/view';
import { foldActivityPairs, groupPatchParts, matchesMailboxSearch, parseMailboxMessage, previewLine, tokenizeInline, type InlineToken } from './chatMailboxParse';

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

// F518762: what the reader shows is what was sent. Each of these lost characters, or a part of itself.
describe('the reader keeps the words of a message', () => {
  const read = (body: string) => {
    const p = parseMailboxMessage({ from: 'desk/agent-1', to: 'desk/agent-2', body, atMs: 1, crossMachine: false });
    const text = (ts: readonly InlineToken[]): string => ts.map((x) => (x.kind === 'bold' ? text(x.tokens) : x.text)).join('');
    return { p, all: [p.subject, ...p.blocks.map((b) => (b.kind === 'code' ? b.text : b.kind === 'list' ? b.items.map(text).join('\n') : text(b.tokens)))].join('\n') };
  };
  it.each([
    ['a glob', 'Look at src/**/a.ts\nand lib/**/b.ts too'],
    ['a power', '2 ** 3 ** 4 is large\nmore'],
    ['a UUID', 'project id:b7cd6c7e-52a3-41e4-ae3e-273c729da528\nmore'],
    ['a whole commit', 'pushed bf640dd7f8e23e1fb2a9236eb5a4298287403df2 now\nmore'],
    ['a range', 'a 871bb370108bc7605e1c75899dd62558e2792ff4..caf233313239aa1b841c4e1ae381053e47c56435 b'],
    ['a file with a checksum in its name', 'control-a65dda12f9dace91.exe'],
    ['a checksum alone on its line', `sum\n${'0123456789abcdef'.repeat(4)}\nend`],
    ['a rule', `head\n${'='.repeat(60)}\nend`],
    ['code between fences on one line', 'run\n```npm test```\nthen push'],
  ])('%s', (_, body) => {
    const { p, all } = read(body);
    for (const word of body.replace(/```/g, '').split(/\s+/)) expect(all).toContain(word);
    expect(p.attachments).toHaveLength(0);
    expect(p.blocks.every((b) => b.kind === 'paragraph')).toBe(true);
  });
  it('a message that begins with a code block keeps the block', () => {
    const { p } = read('```rust\nfn main() {}\n```\nand after it');
    expect(p.subject).toBe('fn main() {}');
    expect(p.blocks.map((b) => b.kind)).toEqual(['code', 'paragraph']);
    expect(p.preview).toContain('and after it');
  });
  it('still draws bold, and base64 as a card', () => {
    expect(read('a **bold word** here').p.blocks[0]).toMatchObject({ tokens: [{ text: 'a ' }, { kind: 'bold' }, { text: ' here' }] });
    expect(read(`part\n${'QUJDZGVm'.repeat(10)}`).p.attachments).toHaveLength(1);
  });
  it('finds a commit and a task written between backticks', () => {
    const { p } = read('see `7979a7389` and `t-13509`');
    for (const q of ['7979a7389', '7979a73', 't-13509']) expect(matchesMailboxSearch(p, q)).toBe(true);
    expect(matchesMailboxSearch(p, 't-1350')).toBe(false);
  });
  it('hides an announcement as activity, never a result (F518764)', () => {
    const activity = (body: string) => read(body).p.isActivity;
    for (const body of ['cargo DONE on Mac, 6790 tests passed, 0 failed', 'cargo DONE, about 20 min', 'cargo DONE 02:31, 3199/0']) expect(activity(body), body).toBe(true);
    for (const body of ['done', '[#project] agent-3: done.', 'laptop agent-3 cargo DONE. Yours now.', 'cargo DONE, 57 passed, 0 failed', 'agent-3: starting a cargo run on laptop']) expect(activity(body)).toBe(true);
    for (const body of ['cargo done, 3 test kırmızı', 'cargo DONE: node 3199 grün, 2 rot', 'DONE t-12: 3 of 9 tests are red, do not release', 'Done, but the migration failed', 'cargo done. May I push?', 'cargo DONE, 3 failed', 'cargo DONE: front_door is red',
      `cargo done. ${'node 3199/0, platform 323/0, '.repeat(6)}`]) expect(activity(body)).toBe(false);
  });
  it('cuts a long first line between two words (F518765)', () => {
    const { p } = read(`${'abcdefghi '.repeat(12)}end`);
    expect(p.subject.endsWith('abcdefghi…')).toBe(true);
    expect(p.preview.startsWith('abcdefghi ')).toBe(true);
  });
});
