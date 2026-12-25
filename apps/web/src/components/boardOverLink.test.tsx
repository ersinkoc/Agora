// @vitest-environment jsdom
// F518994: an open task dialog over a dropped link. The board's buttons read BoardEditContext (undefined while away, as before); the open
// dialog alone goes on with the held edits in their away form (BoardEditAwayContext), and the live ones decide again on the return.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { awayBoardEdit, type BoardEditApi } from '../net/boardEdit';
import { useHeldOverLink } from '../net/overLink';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardEditAwayContext, BoardEditContext } from './BoardTaskDetails';
import { BoardColumns } from './BoardView';

const task = (id: string): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status: 'open', owner: '' });
const model = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'p', project: 'Release', shared: true, folders: [], leases: [], tasks });
function Win({ api, hub, board, linkLive = api !== undefined }: { api: BoardEditApi | undefined; hub: object | undefined; board: BoardModel; linkLive?: boolean }) {
  const held = useHeldOverLink(api, hub, linkLive, true, awayBoardEdit);
  return <BoardEditContext.Provider value={api}><BoardEditAwayContext.Provider value={api ? undefined : held}><BoardColumns board={board} /></BoardEditAwayContext.Provider></BoardEditContext.Provider>;
}
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });
const render = (api: BoardEditApi | undefined, hub: object | undefined, board = model([task('t-1')]), linkLive = api !== undefined) =>
  act(() => root.render(<Win api={api} hub={hub} board={board} linkLive={linkLive} />));
const buttons = (name: string) => [...document.querySelectorAll('button')].filter((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name);
const type = async (el: HTMLInputElement | HTMLTextAreaElement, value: string) => act(async () => {
  Object.getOwnPropertyDescriptor((el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement).prototype, 'value')?.set?.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
});
const form = () => document.querySelector<HTMLFormElement>('[data-board-task-dialog] form');
const submit = () => form()?.querySelector<HTMLButtonElement>('button[type="submit"]');

describe('Add task over a dropped link (F518994)', () => {
  it('keeps every field, Save off and saying why, and nothing on the board offered while away; saves once on the return', async () => {
    const edit = vi.fn(async () => {});
    const api: BoardEditApi = { edit };
    const hub = {};
    render(api, hub);
    await act(async () => buttons('Add task')[0]!.click());
    const title = form()!.querySelector('input')!;
    const [detail, labels] = form()!.querySelectorAll('textarea');
    await type(title, 'Write the release notes');
    await type(detail!, 'Mention the new flags.');
    await type(labels!, 'release');
    render(undefined, hub);
    expect(form()!.querySelector('input')!.value).toBe('Write the release notes');
    expect(form()!.querySelectorAll('textarea')[0]!.value).toBe('Mention the new flags.');
    expect(form()!.querySelectorAll('textarea')[1]!.value).toBe('release');
    expect(submit()!.disabled).toBe(true);
    expect(document.querySelector('[data-board-editor-paused="link-offline"]')?.textContent).toBe(t('link-offline'));
    // The board's own Add task (outside the dialog) is gone while away, as before.
    expect(buttons('Add task').filter((b) => !b.closest('[data-board-task-dialog]'))).toHaveLength(0);
    act(() => form()!.requestSubmit());
    expect(edit).not.toHaveBeenCalled();
    render({ ...api }, hub);
    expect(form()!.querySelector('input')!.value).toBe('Write the release notes');
    expect(submit()!.disabled).toBe(false);
    await act(async () => form()!.requestSubmit());
    expect(edit).toHaveBeenCalledTimes(1);
    expect(edit).toHaveBeenCalledWith('p', { create: expect.objectContaining({ title: 'Write the release notes', detail: 'Mention the new flags.', labels: ['release'] }) }, expect.any(String));
  });

  it('ends when the person may no longer edit: made a viewer with the link live, or back as one after a drop', async () => {
    const hub = {};
    const api: BoardEditApi = { edit: vi.fn(async () => {}) };
    render(api, hub);
    await act(async () => buttons('Add task')[0]!.click());
    // The link stays live and the edits are gone (a viewer now): the editor goes, the words with it.
    render(undefined, hub, model([task('t-1')]), true);
    expect(form()).toBeNull();
    // And a later drop does not bring the last rights back.
    render(undefined, hub, model([task('t-1')]), false);
    expect(form()).toBeNull();
    render(api, hub);
    await act(async () => buttons('Add task')[0]!.click());
    render(undefined, hub, model([task('t-1')]), false);
    expect(form()).not.toBeNull();
    render(undefined, hub, model([task('t-1')]), true);
    expect(form()).toBeNull();
  });

  it('shows nothing of the last session: another sign-in or a Lock while away', async () => {
    render({ edit: vi.fn(async () => {}) }, {});
    await act(async () => buttons('Add task')[0]!.click());
    render(undefined, {});
    expect(form()).toBeNull();
    render(undefined, undefined);
    expect(form()).toBeNull();
  });
});

describe('Edit task over a dropped link, and a task that leaves the board (F518994)', () => {
  const read = vi.fn(async () => ({ detail: 'Old detail', claimRevision: 0 }));
  async function openEditor(api: BoardEditApi, hub: object) {
    render(api, hub);
    await act(async () => buttons('Details for Task t-1')[0]!.click());
    await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    await act(async () => buttons(t('board-task-edit'))[0]!.click());
    await type(form()!.querySelector('input')!, 'A better title');
  }

  it('keeps the edit with Save off while away, and saves it on the return', async () => {
    const edit = vi.fn(async () => {});
    const api: BoardEditApi = { edit, read };
    const hub = {};
    await openEditor(api, hub);
    render(undefined, hub);
    expect(form()!.querySelector('input')!.value).toBe('A better title');
    expect(submit()!.disabled).toBe(true);
    render({ ...api }, hub);
    await act(async () => form()!.requestSubmit());
    expect(edit).toHaveBeenCalledWith('p', { change: expect.objectContaining({ taskId: 't-1', title: 'A better title' }) });
  });

  it('keeps a task deleted meanwhile in view with what was typed, says so, and cannot save it', async () => {
    const edit = vi.fn(async () => {});
    const hub = {};
    await openEditor({ edit, read }, hub);
    render({ edit, read }, hub, model([]));
    expect(form()!.querySelector('input')!.value).toBe('A better title');
    expect(document.querySelector('[data-board-editor-paused="board-task-gone-meanwhile"]')?.textContent).toBe(t('board-task-gone-meanwhile'));
    expect(submit()!.disabled).toBe(true);
    act(() => form()!.requestSubmit());
    expect(edit).not.toHaveBeenCalled();
  });
});

describe('a save whose answer was lost (F518994)', () => {
  const lostEdit = () => vi.fn(async () => { throw Object.assign(new Error('x'), { code: 'node.offline', params: {}, unanswered: true }); });

  it('keeps words typed after it when the board comes back with the task it made (Add task)', async () => {
    const edit = lostEdit();
    const hub = {};
    render({ edit }, hub);
    await act(async () => buttons('Add task')[0]!.click());
    await type(form()!.querySelector('input')!, 'Write the release notes');
    await act(async () => { form()!.requestSubmit(); await new Promise((r) => setTimeout(r, 10)); });
    await type(form()!.querySelector('input')!, 'Write the release notes, and the upgrade steps');
    // The lost create was done: the board comes back with it (the link was away, then live again).
    render(undefined, hub, model([task('t-1')]), false);
    render({ edit }, hub, model([task('t-1'), { ...task('t-2'), title: 'Write the release notes' }]));
    expect(form()!.querySelector('input')!.value).toBe('Write the release notes, and the upgrade steps');
    expect(edit).toHaveBeenCalledTimes(1);
  });

  it('keeps words typed after it when the board comes back with the change it made (Edit task)', async () => {
    const edit = lostEdit();
    const read = vi.fn(async () => ({ detail: 'Old detail', claimRevision: 0 }));
    const hub = {};
    render({ edit, read }, hub);
    await act(async () => buttons('Details for Task t-1')[0]!.click());
    await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    await act(async () => buttons(t('board-task-edit'))[0]!.click());
    await type(form()!.querySelector('input')!, 'A better title');
    await act(async () => { form()!.requestSubmit(); await new Promise((r) => setTimeout(r, 10)); });
    await type(form()!.querySelector('input')!, 'A better title, and shorter');
    render(undefined, hub, model([task('t-1')]), false);
    render({ edit, read }, hub, model([{ ...task('t-1'), title: 'A better title' }]));
    expect(form()!.querySelector('input')!.value).toBe('A better title, and shorter');
    expect(edit).toHaveBeenCalledTimes(1);
  });

  it('keeps the words, says it may be done, and is not sent again by itself', async () => {
    const edit = vi.fn(async () => { throw Object.assign(new Error('x'), { code: 'node.offline', params: {}, unanswered: true }); });
    render({ edit }, {});
    await act(async () => buttons('Add task')[0]!.click());
    await type(form()!.querySelector('input')!, 'Write the release notes');
    await act(async () => { form()!.requestSubmit(); await new Promise((r) => setTimeout(r, 10)); });
    expect(edit).toHaveBeenCalledTimes(1);
    expect(form()!.querySelector('input')!.value).toBe('Write the release notes');
    expect(document.querySelector('[data-board-task-dialog]')?.textContent).toContain(t('board-task-answer-lost'));
  });
});
