// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { ChatLine } from '../net/chat';
import { Item, ToolSteps } from './ChatEntry';

// ADR-0138: how a group of tool calls looks in a chat agent's log. The work line with a bar per step in its kind's colour,
// finished reads in a row folded into one, paths as a dim folder and a bold file name, and what a failed call
// printed open under its row.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const tool = (id: number, name: string, args: Record<string, unknown>, over: Partial<ChatLine> = {}): ChatLine =>
  ({ id, atMs: 0, role: 'agent', kind: 'tool', text: JSON.stringify({ tool: name, arguments: args }), path: '', callId: `c${id}`, ...over });
const read = (id: number, path: string, over: Partial<ChatLine> = {}) => tool(id, `Read ${path}`, { file_path: path }, { callKind: 'read', status: 'completed', ...over });
const draw = (lines: ChatLine[], over: Partial<Parameters<typeof ToolSteps>[0]> = {}) => { act(() => root.render(<ToolSteps lines={lines} open {...over} />)); return host; };
const rows = (h: HTMLElement) => [...h.querySelectorAll(':scope > details > ol > li')];

describe('a group of tool calls (ADR-0138)', () => {
  it.each([['en', 'Read a file', '1 step'], ['tr', '1 dosya okudu', '1 adım']])('names the folded steps with the visible words first (%s)', (lang, words, count) => {
    setLanguage(lang);
    const h = draw([read(1, 'a.ts')], { open: false });
    expect(h.querySelector('[data-steps] > summary')?.textContent).toBe(words + ', ' + count);
  });

  it('folds finished reads in a row into one row that names each file, and opens it to each read', () => {
    const h = draw([read(1, 'src/session/store.ts'), read(2, 'src/session/catalog.ts'), read(3, 'src/doctor.ts'), tool(4, 'execute', { command: 'npm test' }, { callKind: 'run', status: 'completed' })]);
    const list = rows(h);
    expect(list).toHaveLength(2);
    const reads = list[0] as HTMLElement;
    expect(reads.dataset.reads).toBe('3');
    expect(reads.querySelector('summary')?.textContent).toContain('Read3 files: store.ts, catalog.ts, doctor.ts');
    expect(reads.querySelector<HTMLElement>('[data-read-names]')?.title).toBe('src/session/store.ts\nsrc/session/catalog.ts\nsrc/doctor.ts');
    // Each read is still there inside, as its own row with its own mark.
    expect(reads.querySelectorAll(':scope ol > li')).toHaveLength(3);
    expect(reads.querySelectorAll(':scope ol > li [data-status="completed"]')).toHaveLength(3);
    // The header still counts every call.
    expect(h.querySelector('[data-steps]')?.getAttribute('data-steps')).toBe('4');
  });

  it('never hides a read that failed, runs or waits inside the folded row', () => {
    const h = draw([read(1, 'a.ts'), read(2, 'b.ts', { status: 'failed', output: 'no such file' }), read(3, 'c.ts'), read(4, 'd.ts', { status: 'in_progress' })]);
    expect(h.querySelector('[data-reads]')).toBeNull();
    expect(rows(h).map((r) => (r.matches('[data-status]') ? r : r.querySelector('[data-status]'))?.getAttribute('data-status'))).toEqual(['completed', 'failed', 'completed', 'in_progress']);
    // One element per call says its status, as the chat's own checks count them.
    expect(h.querySelectorAll('[data-status]')).toHaveLength(4);
  });

  it('draws one bar per call in its kind\'s colour, red for a failed one, and counts the failed calls in words', () => {
    const h = draw([
      read(1, 'a.ts'), read(2, 'b.ts'),
      tool(3, 'grep', { pattern: 'x' }, { callKind: 'search', status: 'completed' }),
      tool(4, 'Edit a.ts', { file_path: 'a.ts' }, { callKind: 'edit', status: 'completed' }),
      tool(5, '`npm test`', { command: 'npm test' }, { callKind: 'run', status: 'failed', output: 'FAIL 1' }),
      tool(6, 'think', {}, { callKind: 'think', status: 'completed' }),
    ]);
    const strip = h.querySelector('[data-strip]');
    expect(strip?.getAttribute('aria-hidden')).toBe('true');
    expect([...(strip?.children ?? [])].map((s) => [...s.classList].find((c) => c.startsWith('step-kind-')))).toEqual(
      ['step-kind-read', 'step-kind-read', 'step-kind-search', 'step-kind-edit', 'step-kind-failed', 'step-kind-plain'],
    );
    expect(h.querySelector('[data-failed-pill]')?.textContent).toBe('1 failed');
    // t-18414: the count stands beside the words that are shortened, never inside them, and before the arrow.
    const pill = h.querySelector('[data-failed-pill]') as HTMLElement;
    expect(pill.closest('.truncate')).toBeNull();
    expect((pill.parentElement as HTMLElement).classList.contains('flex-none')).toBe(true);
    expect(pill.parentElement?.nextElementSibling?.tagName).toBe('svg');
    // Each step's own bar says the same as its work line's, and a failed call's is the red whatever its kind.
    expect(rows(h).map((r) => [...(r.querySelector('.step-bar')?.classList ?? [])].find((c) => c.startsWith('step-kind-'))))
      .toEqual(['step-kind-read', 'step-kind-search', 'step-kind-edit', 'step-kind-failed', 'step-kind-plain']);
  });

  it('shows what a failed call printed open under its row, also when the call fails after it was drawn', () => {
    const running = tool(1, '`npm test`', { command: 'npm test' }, { callKind: 'run', status: 'in_progress' });
    let h = draw([running], { open: false });
    expect(h.querySelector('.tool-output-failed')).toBeNull();
    h = draw([{ ...running, status: 'failed', output: 'FAIL tests/a.test.ts\nAssertionError: expected 3 to be 2' }], { open: false });
    const box = h.querySelector('.tool-output-failed');
    expect(box).not.toBeNull();
    // Outside the step's own fold: it shows without opening anything inside the group.
    expect(box?.closest('li > details')).toBeNull();
    expect(box?.querySelector('[data-output="failed"]')?.textContent).toContain('expected 3 to be 2');
    // Printed once: the fold holds the command and the input, not the output a second time.
    expect(h.querySelectorAll('[data-output]')).toHaveLength(1);
  });

  it('says a step in the window\'s words when the agent\'s title only names the subject, a path as a dim folder and a bold file name', () => {
    const h = draw([
      tool(1, 'Read packages/core/src/session/store.ts', { file_path: 'packages/core/src/session/store.ts' }, { callKind: 'read', status: 'completed', output: 'x' }),
      tool(2, '`bun run test`', { command: 'bun run test' }, { callKind: 'run', status: 'completed' }),
      tool(3, 'Find every caller of retry in the crate', { pattern: 'retry' }, { callKind: 'search', status: 'completed' }),
    ]);
    const [a, b, c] = rows(h).map((r) => r.querySelector('summary, div') as HTMLElement);
    expect(a?.textContent).toContain('Read');
    const path = a?.querySelector('[data-path]');
    expect(path?.getAttribute('dir')).toBe('ltr');
    expect(path?.getAttribute('title')).toBe('packages/core/src/session/store.ts');
    expect([...(path?.children ?? [])].map((s) => s.textContent)).toEqual(['packages/core/src/session/', 'store.ts']);
    expect(path?.lastElementChild?.className).toContain('font-semibold');
    expect(b?.textContent).toContain('Ran');
    expect(b?.textContent).toContain('bun run test');
    // A title that says more than the subject is kept as the agent wrote it.
    expect(c?.textContent).toContain('Find every caller of retry in the crate');
  });

  it('says a step in the past tense only once it is done: a call that waits, runs, or a change that failed keeps the agent\'s title', () => {
    setLanguage('tr');
    const h = draw([
      tool(1, 'Edit src/a.rs', { file_path: 'src/a.rs' }, { callKind: 'edit', status: 'pending' }),
      tool(2, '`cargo test`', { command: 'cargo test' }, { callKind: 'run', status: 'in_progress' }),
      tool(3, 'Delete src/b.rs', { file_path: 'src/b.rs' }, { callKind: 'delete', status: 'failed' }),
      tool(4, '`cargo build`', { command: 'cargo build' }, { callKind: 'run', status: 'failed', output: 'error' }),
      tool(5, 'Edit src/c.rs', { file_path: 'src/c.rs' }, { callKind: 'edit', status: 'completed' }),
    ]);
    const heads = rows(h).map((r) => (r.querySelector('summary, div')?.textContent ?? ''));
    expect(heads[0]).toContain('Edit src/a.rs');
    expect(heads[0]).not.toContain('Düzenlendi');
    expect(heads[1]).not.toContain('Çalıştırıldı');
    expect(heads[2]).toContain('Delete src/b.rs');
    expect(heads[2]).not.toContain('Silindi');
    // A command that failed did run.
    expect(heads[3]).toContain('Çalıştırıldı');
    expect(heads[4]).toContain('Düzenlendi');
  });

  it('makes hidden characters in a path, a chip and a failed output visible', () => {
    const h = draw([
      read(1, 'src/a‮.ts'), read(2, 'b⁦.ts'),
      tool(3, '`x`', { command: 'x' }, { callKind: 'run', status: 'failed', output: 'bad\u0001' }),
      tool(4, 'Read lib/c​.ts', { file_path: 'lib/c​.ts' }, { callKind: 'read', status: 'failed' }),
    ]);
    const html = h.innerHTML;
    for (const c of ['‮', '⁦', '\u0001', '​']) expect(html, JSON.stringify(c)).not.toContain(c);
  });

  it('keeps a read with a diff, and every row a touch rule, on its own', () => {
    const h = draw([read(1, 'a.ts'), read(2, 'b.ts')]);
    for (const s of h.querySelectorAll('summary')) expect(s.className, s.textContent ?? '').toContain('pointer-coarse:min-h-11');
  });

  // t-16001 (ADR-0138 Amendment A): what the folded line says, and what opens it.
  it('says a failure in red words with the last line it printed, and stays folded', () => {
    const h = draw([read(1, 'a.ts'), tool(2, '`npm test`', { command: 'npm test' }, { callKind: 'run', status: 'failed', output: 'FAIL tests/a.test.ts\nexpected 90 to be 81\n' })], { open: false, flag: 'call-failed' });
    expect((h.querySelector('[data-steps]') as HTMLDetailsElement).open).toBe(false);
    expect(h.querySelector('[data-steps] > summary')?.textContent).toContain('Read a file, ran a command, 1 failed');
    expect(h.querySelector('[data-last-failed]')?.textContent).toBe('expected 90 to be 81');
    expect(rows(h)[1]?.querySelector('[data-step-failed]')?.textContent).toBe('failed');
    // Once another call has finished, the failure is counted but no longer quoted.
    const after = draw([tool(2, '`npm test`', { command: 'npm test' }, { callKind: 'run', status: 'failed', output: 'x' }), read(3, 'b.ts')], { open: false });
    expect(after.querySelector('[data-last-failed]')).toBeNull();
    expect(after.querySelector('[data-failed-pill]')?.textContent).toBe('1 failed');
  });

  it('draws the step that runs now in the live line, and a line the reader opened stays open when it ends', () => {
    const running = tool(2, '`npm test`', { command: 'npm test' }, { callKind: 'run', status: 'in_progress', output: 'RUN\n  one passed\n' });
    let h = draw([read(1, 'a.ts'), running], { open: false, live: true, running: true });
    const line = h.querySelector('[data-live-step]');
    expect(line?.textContent).toContain('Running a command');
    expect(line?.textContent).toContain('npm test');
    expect(line?.textContent).toContain('one passed');
    expect(h.querySelector('[data-kinds]')?.textContent).toBe('Read a file');
    expect(h.querySelectorAll('[data-strip] > *')).toHaveLength(1); // a finished step each; the running one has the ring
    const fold = h.querySelector('[data-steps]') as HTMLDetailsElement;
    act(() => { fold.open = true; });
    h = draw([read(1, 'a.ts'), { ...running, status: 'completed' }], { open: false, live: true, running: true });
    expect(h.querySelector('[data-steps]')).toBe(fold);
    expect(fold.open).toBe(true);
    expect(h.querySelector('[data-live-step]')).toBeNull();
    expect(h.querySelector('[data-kinds]')?.textContent).toBe('Read a file, ran a command');
  });

  it('leaves a read the reader opened where it is when the next read ends', () => {
    let h = draw([read(1, 'a.ts'), { ...read(2, 'b.ts'), status: 'in_progress' }], { running: true });
    const one = rows(h)[0]!.querySelector('details') as HTMLDetailsElement;
    act(() => { one.open = true; one.dispatchEvent(new Event('toggle')); });
    h = draw([read(1, 'a.ts'), read(2, 'b.ts')], { running: true });
    expect(rows(h)[0]!.querySelector('details')).toBe(one);
    expect(one.open).toBe(true);
    expect(h.querySelector('[data-read-names]')).toBeNull();
  });

  it('puts a thought among the steps, before the call it led to', () => {
    const h = draw([read(1, 'a.ts'), read(2, 'b.ts')], { thoughts: [{ id: 'h9', text: '<b>why</b>', atMs: 1000, endMs: 6000, before: 1 }] });
    expect(rows(h).map((r) => (r.hasAttribute('data-thought') ? 'thought' : 'step'))).toEqual(['step', 'thought', 'step']);
    expect(rows(h)[1]?.textContent).toContain('5.0 s');
    expect(rows(h)[1]?.textContent).toContain('<b>why</b>');
    expect(h.querySelector('[data-kinds]')?.textContent).toBe('Thought, read 2 files');
  });

  it('keeps the first three changes of a line in sight, and says how many more are inside', () => {
    const edit = (id: number) => tool(id, `Edit ${id}.ts`, { file_path: `${id}.ts` }, { callKind: 'edit', status: 'completed' });
    const change = (id: number): ChatLine => ({ id: id + 100, atMs: 0, role: 'agent', kind: 'diff', text: '@@ -1 +1 @@\n-a\n+b\n', path: `${id}.ts` });
    const show = (ids: number[]) => {
      act(() => root.render(<Item item={{ kind: 'steps', id: 's', lines: ids.map(edit) }} diffs={new Map(ids.map((id) => [id, change(id)]))} notice={() => null} />));
      return host;
    };
    expect(show([1, 2, 3]).querySelectorAll('[data-diff-card]')).toHaveLength(3);
    const line = host.querySelector('[data-steps]') as HTMLDetailsElement;
    const cards = [...host.querySelectorAll('[data-diff-card]')];
    act(() => { line.open = true; });
    expect(host.querySelector('[data-changes-inside]')).toBeNull();
    expect(host.querySelectorAll('ol [data-diff-path]')).toHaveLength(0);
    expect([...show([1, 2, 3, 4]).querySelectorAll('[data-diff-card]')]).toEqual(cards);
    expect(host.querySelector('[data-steps]')).toBe(line);
    expect(line.open).toBe(true);
    expect(host.querySelector('[data-changes-inside]')?.textContent).toBe('1 more change inside');
    expect(host.querySelectorAll('ol [data-diff-path]')).toHaveLength(1);
  });

  it('stays open, the same line, when its first change arrives', () => {
    const edit = tool(1, 'Edit 1.ts', { file_path: '1.ts' }, { callKind: 'edit', status: 'completed' });
    const change: ChatLine = { id: 101, atMs: 0, role: 'agent', kind: 'diff', text: '@@ -1 +1 @@\n-a\n+b\n', path: '1.ts' };
    const show = (diffs: ReadonlyMap<number, ChatLine>) => act(() => root.render(<Item item={{ kind: 'steps', id: 's', lines: [edit] }} diffs={diffs} notice={() => null} />));
    show(new Map());
    const line = host.querySelector('[data-steps]') as HTMLDetailsElement;
    act(() => { line.open = true; });
    show(new Map([[1, change]]));
    expect(host.querySelector('[data-steps]')).toBe(line);
    expect(line.open).toBe(true);
    expect(host.querySelectorAll('[data-diff-card]')).toHaveLength(1);
  });
});
