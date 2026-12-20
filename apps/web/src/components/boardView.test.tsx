import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { COLUMN_PAGE, TITLE_MAX, columnsOf, plain } from './boardColumns';
import { BoardColumns } from './BoardView';
import { BoardTaskNavigation } from './boardTaskNavigation';
import { AcknowledgeHandoffContext } from './BoardHandoffs';

const task = (id: string, status: BoardTaskModel['status'], extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({ id, title: `T${id}`, status, owner: status === 'open' ? '' : 'Ada', ...extra });
const board = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'p', project: 'proj', folders: [], tasks, leases: [] });

describe('board columns', () => {
  it('maps open, claimed and done to Backlog, Doing and Done in that order, with Blocked always before Done', () => {
    const cols = columnsOf([task('1', 'done'), task('2', 'open'), task('3', 'claimed'), task('4', 'open')]);
    expect(cols.map((c) => [c.id, c.cards.map((x) => x.id)])).toEqual([['backlog', ['2', '4']], ['doing', ['3']], ['blocked', []], ['done', ['1']]]);
  });
  // ADR-0163: an open task that waits is Blocked whatever its stage; To do shows only where the hub keeps the stage.
  it('puts a waiting open task in Blocked and a To do one in To do where the board has it', () => {
    const tasks = [
      task('1', 'open', { fields: { stage: 1 } }), task('2', 'open', { fields: { stage: 1, waits: true } }),
      task('3', 'open', { waitsOnArchived: true }), task('4', 'claimed', { fields: { waits: true, stage: 1 } }), task('5', 'open'),
    ];
    const ids = (todo: boolean) => columnsOf(tasks, {}, false, undefined, todo).map((c) => [c.id, c.cards.map((x) => x.id)]);
    expect(ids(true)).toEqual([['backlog', ['5']], ['todo', ['1']], ['doing', ['4']], ['blocked', ['2', '3']], ['done', []]]);
    expect(ids(false)).toEqual([['backlog', ['1', '5']], ['doing', ['4']], ['blocked', ['2', '3']], ['done', []]]);
    expect(columnsOf(tasks, {}, true, undefined, true).map((c) => c.id)).toEqual(['backlog', 'todo', 'doing', 'review', 'blocked', 'done']);
  });
  // ADR-0195: a task whose dependencies wait in Review can start: it stays in its column and says what it waits for.
  it('keeps a task that waits for a review in its column and says so on its card', () => {
    setLanguage('en');
    const waiting = [task('1', 'open', { fields: { waitsOnReview: true } }), task('2', 'claimed', { fields: { waitsOnReview: true } })];
    expect(columnsOf(waiting).map(c => [c.id, c.cards.map(x => x.id)])).toEqual([['backlog', ['1']], ['doing', ['2']], ['blocked', []], ['done', []]]);
    const html = renderToStaticMarkup(<BoardColumns board={board(waiting)} />);
    expect(html.split(t('board-card-waits-on-review')).length - 1).toBe(2);
    expect(html).not.toContain(t('board-card-waits'));
  });
  it('caps a spammed column and counts the rest', () => {
    const many = Array.from({ length: 5000 }, (_, i) => task(String(i), 'open'));
    const backlog = columnsOf(many)[0]!;
    expect(backlog.total).toBe(5000);
    expect(backlog.cards).toHaveLength(COLUMN_PAGE);
    expect(columnsOf(many, { backlog: 400 })[0]!.cards).toHaveLength(400);
    const html = renderToStaticMarkup(<BoardColumns board={board(many)} />);
    expect((html.match(/data-task-id/g) ?? []).length).toBeLessThanOrEqual(COLUMN_PAGE);
  });
});

describe('untrusted task text', () => {
  it('makes hidden Unicode in one-line board text visible', () => {
    expect(plain('Ta\u3164sk\u034f', TITLE_MAX)).toBe('Ta\\u{3164}sk\\u{34f}');
  });
  it('verifies one-line board text across isolate, private-use and control characters', () => {
    expect(plain('模型\u2066', TITLE_MAX)).toBe('模型\\u{2066}');
    expect(plain('İş\ue000\u0001', TITLE_MAX)).toBe('İş\\u{e000}\\u{1}');
  });
  it('cuts to a short plain line and names control and bidirectional characters', () => {
    expect(plain('a‮b\u0007c\n\nd', 50)).toBe('a\\u{202e}b\\u{7}c d');
    const cut = plain('x'.repeat(10_000), TITLE_MAX);
    expect(Array.from(cut)).toHaveLength(TITLE_MAX);
    expect(cut.endsWith('…')).toBe(true);
  });
  it('ends a cut line of emoji in the ellipsis, keeps one that fits, and never leaves half an emoji', () => {
    const smile = '\u{1f600}';
    for (const max of [3, 24, 48, TITLE_MAX]) {
      const cut = plain(smile.repeat(max + 1), max);
      expect(cut).toBe(`${smile.repeat(max - 1)}…`);
    }
    expect(plain(smile.repeat(24), 24)).toBe(smile.repeat(24));
    expect(plain('x'.repeat(25), 24)).toBe(`${'x'.repeat(23)}…`);
    // The cut falls inside a pair: only whole characters are kept.
    const split = plain(`a${smile.repeat(48)}`, 24);
    expect(split).toBe(`a${smile.repeat(22)}…`);
    expect(split).not.toMatch(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/);
  });
  for (const lang of ['en', 'tr'] as const) {
    it(`renders markup and links as text (${lang})`, () => {
      setLanguage(lang);
      const evil = task('1', 'open', { title: '<img src=x onerror=alert(1)> [click](https://evil.example) <b>hi</b>' });
      const html = renderToStaticMarkup(<BoardColumns board={board([evil, task('2', 'claimed', { owner: '<script>x</script>', held: ['a', 'b', 'c', 'd', 'e'], ownerSkips: true, ownerState: 'working' })])} />);
      expect(html).not.toContain('<img');
      expect(html).not.toContain('<script');
      expect(html).not.toContain('<b>');
      expect(html).not.toContain('<a ');
      expect(html).toContain('&lt;img');
      expect(html).not.toMatch(/>board-[a-z-]+</); // no message id leaks through
    });
  }
  it('says so when the board has no tasks, in the UI vocabulary', () => {
    setLanguage('en');
    // A shared board (t-5393: a board that is not shared says whose agents add its tasks, tested below).
    const html = renderToStaticMarkup(<BoardColumns board={{ ...board([]), shared: true }} />);
    expect(html).toContain('No tasks yet');
    expect(html).not.toMatch(/claim|lease|mesh/i);
    // The kit's empty state (a tinted icon chip, a title and one line), and no empty columns under it.
    expect(html).toMatch(/class="kit-empty kit-tone-accent" role="status"><svg viewBox="0 0 96 72" class="kit-art"/);
    expect(html).toContain('Tasks that agents add for this project appear here.');
    expect(html).not.toContain('data-column');
  });
});

describe('the board look', () => {
  beforeEach(() => setLanguage('en'));
  it('heads each column with its mark, hue and count, and draws the tasks as kit cards', () => {
    const html = renderToStaticMarkup(<BoardColumns board={board([task('1', 'open'), task('2', 'claimed', { ownerState: 'working' }), task('3', 'done')])} />);
    for (const [col, tone] of [['backlog', 'plain'], ['doing', 'working'], ['done', 'finished']]) {
      expect(html).toMatch(new RegExp(`data-column="${col}"[^>]*><h3 id="[^"]+" class="[^"]*kit-tone-${tone}`));
    }
    // t-11729: the count, then the column's fold at the end of its head.
    expect(html).toMatch(/<span class="kit-tag">1<\/span><button type="button" class="ide-iconbtn[^"]*" data-lane-fold="" aria-label="Fold Backlog"/);
    expect(html.match(/class="kit-card kit-card--dense/g)).toHaveLength(3);
    expect(html).toContain('kit-pill kit-tone-working'); // the owner's state as the kit pill
    expect(html).not.toMatch(/needs-you|tint-needs/); // nothing on the board is amber unless an agent needs you
  });
  it('says a column is empty in a quiet dashed frame once the person unfolds it; until then it is a strip with its name and count', () => {
    // t-11729: a column the whole board has nothing in starts folded.
    const folded = renderToStaticMarkup(<BoardColumns board={board([task('1', 'open')])} />);
    expect(folded).toMatch(/data-column="doing"[^>]*><button type="button" class="board-lane-strip[^"]*" data-lane-unfold="" aria-expanded="false" title="Show Doing, 0 tasks"/);
    const kept = JSON.stringify({ order: ['hub:p'], boards: { 'hub:p': { 'col:doing': { fold: false } } } });
    vi.stubGlobal('localStorage', { getItem: (key: string) => key === 'agora.board.lanes.v1' ? kept : null, setItem: () => {} });
    try {
      const html = renderToStaticMarkup(<BoardColumns board={board([task('1', 'open')])} />);
      expect(html).toMatch(/border-dashed[^>]*>Nothing in progress\.</);
    } finally { vi.unstubAllGlobals(); }
  });
});
beforeEach(() => setLanguage('en'));

it('shows unresolved handoffs and only offers acknowledgment when an action is available', () => {
  setLanguage('en');
  const data = board([task('1', 'claimed', { handoffs: [
    { id: 'one', receiver: 'West agent', state: 'unresolved', acknowledged: false, errorCode: '' },
    { id: 'two', receiver: 'Old agent', state: 'failed', acknowledged: false, errorCode: 'mesh.recipient_unknown' },
  ] })]);
  const columns = <BoardColumns board={data} />;
  expect(renderToStaticMarkup(columns)).not.toContain('Acknowledge unconfirmed handoff');
  const html = renderToStaticMarkup(<AcknowledgeHandoffContext.Provider value={async () => {}}>{columns}</AcknowledgeHandoffContext.Provider>);
  expect(html).toContain('Acknowledge unconfirmed handoff');
  expect(html).toContain('Handoff history');
  expect(html).toContain('mesh.recipient_unknown');
});

it('limits navigation to available actions and keeps workspace and branch text inert', () => {
  const active = { agentId: 'node/one', path: '/repo/<img>', branch: 'https://example.test/branch', online: true, conversation: false };
  const columns = <BoardColumns board={board([
    task('live', 'claimed', { context: active }),
    task('ended', 'done', { context: { ...active, online: false, branch: 'stopped' } }),
  ])} />;
  const html = renderToStaticMarkup(<BoardTaskNavigation.Provider value={{ files: () => true, conversation: () => true }}>{columns}</BoardTaskNavigation.Provider>);
  expect(html).toContain('/repo/&lt;img&gt;');
  expect(html).toContain('https://example.test/branch');
  expect(html).toContain('stopped');
  expect(html).not.toMatch(/<img|<a |Conversation|>History</);
  expect(html.match(/aria-label="Files"/g)).toHaveLength(1);
});

it('shows the live owner state only on claimed cards', () => {
  const claimed = task('doing', 'claimed', { ownerState: 'working' });
  const review = task('review', 'review', { ownerState: 'idle' });
  const done = task('done', 'done', { ownerState: 'idle' });
  const html = renderToStaticMarkup(<BoardColumns board={board([claimed, review, done])} />);
  expect(html.match(/class="kit-pill /g)).toHaveLength(1);
  expect(html).toContain('kit-pill kit-tone-working');
});

it('gives all three context icons matching tooltips and accessible names', () => {
  const context = { agentId: 'west/one', online: true, conversation: true, branch: 'main', path: '/repo' };
  const columns = <BoardColumns board={board([task('1', 'claimed', { context })])} />;
  const actions = { conversation: () => true, files: () => true, history: () => true };
  const html = renderToStaticMarkup(<BoardTaskNavigation.Provider value={actions}>{columns}</BoardTaskNavigation.Provider>);
  for (const label of ['Conversation', 'Files', 'History']) {
    expect(html).toContain(`aria-label="${label}" title="${label}"`);
  }
});

it('shows compact task metadata, the whole title up to its cut, and keeps the full title and paths available', () => {
  const title = 'A long title that needs two lines '.repeat(8).trim();
  const data = task('1', 'claimed', {
    title,
    owner: 'West agent',
    ownerAvatar: { kind: 'codex', accent: 'var(--agent-1)' },
    machine: { id: 'west', name: 'West' },
    pickedUp: { atMs: 42 },
    ownerSkips: true,
    subtasks: { accepted: 2, total: 5 },
    parent: { id: 'p/2', title: '<b>Parent</b>' },
    context: { agentId: 'west/one', online: true, conversation: true, branch: 'feat/parser', path: 'C:\\src\\parser' },
    held: ['first.rs', 'second.rs'],
  });
  const html = renderToStaticMarkup(<BoardColumns board={board([data])} />);
  expect(html).toContain(`title="${title}"`);
  // R4-1: the card shows the whole title up to the cut, never a two-line clamp.
  expect(html).not.toContain('line-clamp');
  expect(html).toContain(`>${plain(title, TITLE_MAX)}</button>`);
  expect(html).toContain('kit-avatar__icon');
  expect(html).toContain('feat/parser');
  expect(html).toContain('>parser</span>');
  expect(html).toContain('aria-label="2 of 5 subtasks accepted"');
  expect(html).toContain('>2/5</span>');
  expect(html).toContain('>2 files held</summary>');
  expect(html).not.toContain('second.rs');
  expect(html).toContain('>Picked up</');
  expect(html).toContain('Does not ask');
  expect(html).toContain('&lt;b&gt;Parent&lt;/b&gt;');
});

// t-5393 (UI round 9, finding 5): an empty board says how a task gets onto it. A machine's own board (a project on one machine,
// ADR-0039) is written by that machine; this window cannot add to it, so its empty state names the machine, says its agents add the
// tasks, and what a person can do. A shared board keeps the plain hint (its Add task is the second area's head's).
describe.each(['en', 'tr'] as const)('an empty board in %s', (lang) => {
  beforeEach(() => setLanguage(lang));
  const text = (b: BoardModel) => renderToStaticMarkup(<BoardColumns board={b} />).replace(/<[^>]*>/g, ' ').replace(/&#x27;/g, "'").replace(/&amp;/g, '&');
  const folder = (machine: string) => ({ nodeId: machine, machine, path: '/p' });
  it('on a project on one machine (not shared), names the machine and says how a task gets there', () => {
    const one = { ...board([]), folders: [folder('laptop')] };
    expect(text(one)).toContain(t('board-view-empty-local', { machine: 'laptop' }));
    expect(t('board-view-empty-local', { machine: 'laptop' })).toContain('laptop');
    expect(text(one)).not.toContain(t('board-view-empty-hint'));
  });
  it('on a machine\'s own Review board, names its writer', () => {
    const own = { ...board([]), writer: { id: 'n1', name: 'desk' }, folders: [folder('laptop')] };
    expect(text(own)).toContain(t('board-view-empty-local', { machine: 'desk' }));
  });
  it('with no single machine to name, says the same without one', () => {
    expect(text(board([]))).toContain(t('board-view-empty-local-any'));
    expect(t('board-view-empty-local-any')).not.toBe('board-view-empty-local-any');
  });
  it('on a shared board, keeps the plain hint', () => {
    const shared = { ...board([]), shared: true };
    expect(text(shared)).toContain(t('board-view-empty-hint'));
    expect(text(shared)).not.toContain(t('board-view-empty-local-any'));
  });
});
