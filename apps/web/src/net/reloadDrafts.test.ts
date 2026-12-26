// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { setDraftOwner, clearReloadDrafts, draftBusy, draftMoved, registerReloadDraft, saveReloadDrafts, takeReloadDraft } from './reloadDrafts';

// A fresh copy of the module (a reload) keeps its page listeners; each is cleared after its test, so none writes into the next one's.
const copies: { clearReloadDrafts(): void }[] = [];
afterEach(() => { vi.restoreAllMocks(); clearReloadDrafts(); for (const m of copies.splice(0)) m.clearReloadDrafts(); });

describe('keeping drafts during an update reload', () => {
  it('adopts drafts written before the first owner marker without forgetting a live composer', () => {
    sessionStorage.setItem('agora.reloadDrafts.v1', JSON.stringify({ old: { text: 'keep across update' } }));
    const remove = registerReloadDraft('new', () => ({ text: 'already drawn' }));
    setDraftOwner('local', 'owner');
    expect(takeReloadDraft('old')).toEqual({ text: 'keep across update' });
    expect(saveReloadDrafts()).toBeUndefined();
    expect(takeReloadDraft('new')).toEqual({ text: 'already drawn' });
    remove();
  });

  it('says to deal with waiting images before a requested update', () => {
    const remove = registerReloadDraft('large', () => ({ text: 'keep', missingImages: true, imagesNotKept: true }));
    expect(saveReloadDrafts()).toBe('images');
    remove();
  });

  it('does not hold the update for images lost in an earlier reload: the chat says so already, and there are none to send or remove', () => {
    const remove = registerReloadDraft('lost', () => ({ text: 'keep', missingImages: true }));
    expect(saveReloadDrafts()).toBeUndefined();
    expect(takeReloadDraft('lost')).toEqual({ text: 'keep', missingImages: true });
    remove();
  });

  it('restores a snapshot once and only into its own composer', () => {
    const remove = registerReloadDraft('team-chat:chat:repo', () => ({ body: 'notes', to: 'repo\n', requestKey: 'key' }));
    expect(saveReloadDrafts()).toBeUndefined();
    remove();
    expect(takeReloadDraft('team-chat:sidebar:repo')).toBeUndefined();
    expect(takeReloadDraft('team-chat:chat:repo')).toEqual({ body: 'notes', to: 'repo\n', requestKey: 'key' });
    expect(takeReloadDraft('team-chat:chat:repo')).toBeUndefined();
  });

  it('keeps the window in place if a send is pending or storage refuses the draft', () => {
    const done = registerReloadDraft('prompt:agent', () => draftBusy);
    expect(saveReloadDrafts()).toBe('busy');
    done();
    const remove = registerReloadDraft('prompt:agent', () => ({ text: 'draft' }));
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('storage blocked'); });
    expect(saveReloadDrafts()).toBe('unavailable');
    expect(takeReloadDraft('prompt:agent')).toBeUndefined();
    remove();
  });
});

describe('keeping drafts when the window goes away by itself (F518531)', () => {
  const seen = (state: 'hidden' | 'visible') => { vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(state); document.dispatchEvent(new Event('visibilitychange')); };
  afterEach(() => { seen('visible'); clearReloadDrafts(); });

  it('keeps what is typed while the window is hidden, for a page the phone throws away, and forgets it when the window is back', () => {
    const remove = registerReloadDraft('prompt:a', () => ({ text: 'half a thought' }));
    seen('hidden');
    expect(sessionStorage.length).toBe(1);
    seen('visible');
    // The page lived: the composer has it, and a copy would come back later as an old draft.
    expect(sessionStorage.length).toBe(0);
    seen('hidden');
    remove();
    expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
  });

  it('keeps it for a plain reload, which hides nothing first', () => {
    const remove = registerReloadDraft('prompt:a', () => ({ text: 'half a thought' }));
    window.dispatchEvent(new Event('pagehide'));
    remove();
    expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
  });

  it('leaves the draft of a composer not opened again since the last reload where it is', () => {
    const first = registerReloadDraft('prompt:a', () => ({ text: 'for a' }));
    saveReloadDrafts();
    first();
    const second = registerReloadDraft('prompt:b', () => ({ text: 'for b' }));
    seen('hidden');
    seen('visible');
    expect(takeReloadDraft('prompt:b')).toBeUndefined();
    expect(takeReloadDraft('prompt:a')).toEqual({ text: 'for a' });
    second();
  });

  it('follows a message whose answer comes while the window is hidden, and one busy composer does not lose the others', () => {
    let mine: object | undefined = { text: 'on its way', key: 'k' };
    const a = registerReloadDraft('prompt:a', (leaving) => (leaving ? mine : draftBusy));
    const b = registerReloadDraft('team-chat:chat:p', () => draftBusy);
    const c = registerReloadDraft('prompt:c', () => ({ text: 'c' }));
    seen('hidden');
    expect(JSON.parse(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '{}')).toEqual({ 'prompt:a': { text: 'on its way', key: 'k' }, 'prompt:c': { text: 'c' } });
    mine = undefined;
    draftMoved();
    expect(JSON.parse(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '{}')).toEqual({ 'prompt:c': { text: 'c' } });
    a(); b(); c();
  });

  it('keeps nothing for the next person once the window is locked or signed out, also while it is hidden', () => {
    const first = registerReloadDraft('prompt:a', () => ({ text: 'mine' }));
    saveReloadDrafts();
    seen('hidden');
    clearReloadDrafts();
    first();
    seen('visible');
    expect(sessionStorage.length).toBe(0);
  });
});

describe("chats already left: the stored record's bound (t-13750)", () => {
  // A reload: the page's memory goes, this tab's storage stays.
  const fresh = async () => { vi.resetModules(); const m = await import('./reloadDrafts'); copies.push(m); return m; };
  afterEach(() => { sessionStorage.clear(); });

  it('keeps the newest ten left drafts over reloads, not ten more at each', async () => {
    for (let round = 0; round < 3; round++) {
      const m = await fresh();
      for (let i = 0; i < 10; i++) m.keepLeftDraft(`prompt:r${round}-${i}`, { text: `round ${round} draft ${i}` });
      window.dispatchEvent(new Event('pagehide'));
    }
    const stored = JSON.parse(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '{}') as Record<string, unknown>;
    expect(Object.keys(stored)).toHaveLength(10);
    expect(Object.keys(stored).every((k) => k.startsWith('prompt:r2-'))).toBe(true);
  });

  it("never costs the open chat's draft: a storage that refuses the left ones still keeps it", async () => {
    const m = await fresh();
    const setItem = Storage.prototype.setItem;
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key: string, value: string) {
      if (value.length > 50_000) throw new DOMException('full', 'QuotaExceededError');
      setItem.call(this, key, value);
    });
    for (let i = 0; i < 10; i++) m.keepLeftDraft(`prompt:left-${i}`, { text: 'x'.repeat(20_000) });
    const remove = m.registerReloadDraft('prompt:open', () => ({ text: 'the open chat' }));
    window.dispatchEvent(new Event('pagehide'));
    remove();
    expect(m.takeReloadDraft('prompt:open')).toEqual({ text: 'the open chat' });
    expect(m.saveReloadDrafts()).toBeUndefined();
  });
});

describe("chats already left, with their waiting images (t-13424 joined with t-13750)", () => {
  const fresh = async () => { vi.resetModules(); const m = await import('./reloadDrafts'); copies.push(m); return m; };
  afterEach(() => { sessionStorage.clear(); });
  const KEY = 'agora.reloadDrafts.v1';
  const record = () => JSON.parse(sessionStorage.getItem(KEY) ?? '{}') as Record<string, Record<string, unknown>>;
  // Stands in for components/draftImages.ts: the whole set within the budget, or marked missing.
  const pictures = (name: string, bytes: number) => (budget: { left: number }) => {
    if (bytes > budget.left) return { missingImages: true };
    budget.left -= bytes;
    return { images: [{ name, data: 'R0lG' }] };
  };
  const MiB = 1024 * 1024;

  it('lets the open chats draw on the image allowance first, then the chats left, newest first', async () => {
    const m = await fresh();
    m.keepLeftDraft('prompt:old', { text: 'old', key: 'k-old', imageBytes: 0.4 * MiB, images: pictures('old.gif', 0.4 * MiB) });
    m.keepLeftDraft('prompt:new', { text: 'new', key: 'k-new', imageBytes: 0.4 * MiB, images: pictures('new.gif', 0.4 * MiB) });
    const remove = m.registerReloadDraft('prompt:open', (_leaving, budget) => ({ text: 'open', ...pictures('open.gif', 0.9 * MiB)(budget) }));
    expect(m.leftImagesNotKept()).toEqual(['prompt:old']);
    window.dispatchEvent(new Event('pagehide'));
    remove();
    const r = record();
    expect(r['prompt:open']?.images).toBeDefined();
    expect(r['prompt:new']).toMatchObject({ text: 'new', key: 'k-new', left: true });
    expect(r['prompt:new']?.images).toBeDefined();
    // Not kept: said missing, and the message it went with is no longer the same one, so its key goes.
    expect(r['prompt:old']).toEqual({ text: 'old', missingImages: true, left: true });
    // The chats left are first in the record, the newest last; the open one after them.
    expect(Object.keys(r)).toEqual(['prompt:old', 'prompt:new', 'prompt:open']);
  });

  it("does not hold the update notice's Reload for a chat left (the notice names it before), only for the open chat", async () => {
    const m = await fresh();
    m.keepLeftDraft('prompt:left', { text: 'words', imageBytes: 2 * MiB, images: pictures('big.gif', 2 * MiB) });
    expect(m.leftImagesNotKept()).toEqual(['prompt:left']);
    expect(m.saveReloadDrafts()).toBeUndefined();
    expect(record()['prompt:left']).toEqual({ text: 'words', missingImages: true, left: true });
    sessionStorage.clear();
    const remove = m.registerReloadDraft('prompt:open', (_leaving, budget) => {
      const kept = pictures('o.gif', 2 * MiB)(budget);
      return { text: 'x', ...kept, ...('missingImages' in kept && { imagesNotKept: true }) };
    });
    expect(m.saveReloadDrafts()).toBe('images');
    remove();
  });

  it('keeps an image-only draft with no room as its loss, once, and with no key: also when it was missing already', async () => {
    const m = await fresh();
    const remove = m.registerReloadDraft('prompt:open', (_leaving, budget) => ({ text: 'open', ...pictures('open.gif', 1.5 * MiB)(budget) }));
    m.keepLeftDraft('prompt:only', { text: '', key: 'k1', imageBytes: 10, images: pictures('only.gif', 10) });
    m.keepLeftDraft('prompt:lost', { text: '', key: 'k2', missingImages: true });
    window.dispatchEvent(new Event('pagehide'));
    remove();
    const r = record();
    expect(r['prompt:open']?.images).toBeDefined();
    expect(r['prompt:only']).toEqual({ text: '', missingImages: true, left: true });
    expect(r['prompt:lost']).toEqual({ text: '', missingImages: true, left: true });
  });

  it("gives up in order when storage refuses: left images, left drafts, open images; never the open chat's words", async () => {
    const m = await fresh();
    const setItem = Storage.prototype.setItem;
    let refuse: (value: string) => boolean = () => false;
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key: string, value: string) {
      if (refuse(value)) throw new DOMException('full', 'QuotaExceededError');
      setItem.call(this, key, value);
    });
    for (let i = 0; i <= 10; i++) m.keepLeftDraft(`prompt:left-${i}`, { text: `left ${i}`, key: `k${i}`, imageBytes: 10, images: pictures(`lpic-${i}.gif`, 10) });
    const remove = m.registerReloadDraft('prompt:open', (_leaving, budget) => ({ text: 'the open chat', key: 'ko', ...pictures('open.gif', 10)(budget) }));
    const store = () => { sessionStorage.clear(); m.saveReloadDrafts(); return record(); };

    refuse = (value) => value.includes('lpic-');
    let r = store();
    expect(Object.keys(r)).toHaveLength(11); // ten left (the oldest went), the open one
    expect(r['prompt:left-0']).toBeUndefined();
    expect(r['prompt:left-10']).toEqual({ text: 'left 10', missingImages: true, left: true });
    expect(r['prompt:open']).toMatchObject({ text: 'the open chat', key: 'ko' });

    refuse = (value) => value.includes('"left"');
    r = store();
    expect(Object.keys(r)).toEqual(['prompt:open']);
    expect(r['prompt:open']?.images).toBeDefined();

    refuse = (value) => value.includes('open.gif') || value.includes('"left"');
    // The page going away by itself gives up the open chat's images too, never its words.
    sessionStorage.clear();
    window.dispatchEvent(new Event('pagehide'));
    expect(record()).toEqual({ 'prompt:open': { text: 'the open chat', missingImages: true } });
    window.dispatchEvent(new Event('pageshow'));

    // A pressed Reload does not (agent-305): it says 'images', or 'unavailable' when even that would not do, and leaves the storage as
    // it was before the press, so a cancelled Reload leaves nothing to come back later.
    const before = JSON.stringify({ 'prompt:earlier': { text: 'stored before the press' } });
    sessionStorage.setItem(KEY, before);
    expect(m.saveReloadDrafts()).toBe('images');
    expect(sessionStorage.getItem(KEY)).toBe(before);
    refuse = (value) => value.includes('the open chat');
    expect(m.saveReloadDrafts()).toBe('unavailable');
    expect(sessionStorage.getItem(KEY)).toBe(before);
    remove();
  });

  it('names a chat left whose images are more than a reload can ever keep, and stores its words with the loss', async () => {
    const m = await fresh();
    m.keepLeftDraft('prompt:huge', { text: 'look', missingImages: true, imagesTooLarge: true });
    m.keepLeftDraft('prompt:image-only', { text: '', missingImages: true, imagesTooLarge: true });
    expect(m.leftImagesNotKept()).toEqual(['prompt:huge', 'prompt:image-only']);
    expect(m.saveReloadDrafts()).toBeUndefined();
    expect(record()['prompt:huge']).toEqual({ text: 'look', missingImages: true, left: true });
    expect(record()['prompt:image-only']).toEqual({ text: '', missingImages: true, left: true });
  });

  it('keeps the allowance over reloads: drafts stored by an earlier page draw on what is left, and the notice names them before', async () => {
    // Stored images as long as their bytes in base64, so the record's own size says what it holds.
    const sized = (name: string, bytes: number) => (budget: { left: number }) => {
      if (bytes > budget.left) return { missingImages: true };
      budget.left -= bytes;
      return { images: [{ name, data: 'A'.repeat((bytes / 3) * 4) }] };
    };
    const first = await fresh();
    first.keepLeftDraft('prompt:one', { text: 'first', key: 'k1', imageBytes: 0.75 * MiB, images: sized('one.gif', 0.75 * MiB) });
    expect(first.saveReloadDrafts()).toBeUndefined();
    first.keepLeftDraft('prompt:one'); // that page is gone: only its stored record is left
    expect(record()['prompt:one']?.images).toBeDefined();
    // The next page: a newer chat left with 1 MiB; the first page's 0.75 MiB no longer fits beside it.
    const second = await fresh();
    second.keepLeftDraft('prompt:two', { text: 'second', imageBytes: 1 * MiB, images: sized('two.gif', 1 * MiB) });
    expect(second.leftImagesNotKept()).toEqual(['prompt:one']);
    window.dispatchEvent(new Event('pagehide'));
    const r = record();
    expect(r['prompt:two']?.images).toBeDefined();
    expect(r['prompt:one']).toEqual({ text: 'first', missingImages: true, left: true });
    const total = JSON.stringify(Object.values(r).flatMap((v) => (v as { images?: { data: string }[] }).images ?? []).map((i) => i.data)).length;
    expect((total * 3) / 4).toBeLessThanOrEqual(1.5 * MiB + 64);
    window.dispatchEvent(new Event('pageshow'));
  });

  it('reads the stored record once for the notice, not at every key while it is up (agent-305: input comes first)', async () => {
    sessionStorage.setItem(KEY, JSON.stringify({ 'prompt:old': { text: 'x', images: [{ name: 'a.gif', data: 'A'.repeat(2_200_000) }], left: true } }));
    const m = await fresh();
    const parse = vi.spyOn(JSON, 'parse');
    for (let i = 0; i < 20; i++) { m.draftMoved(); m.leftImagesNotKept(); }
    expect(parse).toHaveBeenCalledTimes(1);
    expect(m.leftImagesNotKept()).toEqual(['prompt:old']);
  });

  it('counts a stored draft whose images are not a list of strings as none, without failing', async () => {
    sessionStorage.setItem(KEY, JSON.stringify({ 'prompt:odd': { text: 'x', images: [{ name: 1, data: 5 }, null], left: true }, 'prompt:bad': { text: 'y', images: 'no', left: true } }));
    const m = await fresh();
    expect(m.leftImagesNotKept()).toEqual([]);
    expect(m.saveReloadDrafts()).toBeUndefined();
  });

  it('keeps nothing of a chat left for another person or hub, or after Lock', async () => {
    const m = await fresh();
    m.setDraftOwner('hub-a', 'person-a');
    m.keepLeftDraft('prompt:left', { text: 'private', imageBytes: 10, images: pictures('private.gif', 10) });
    m.setDraftOwner('hub-a', 'person-b');
    window.dispatchEvent(new Event('pagehide'));
    expect(JSON.stringify(sessionStorage)).not.toContain('private');
    m.keepLeftDraft('prompt:left', { text: 'private', imageBytes: 10, images: pictures('private.gif', 10) });
    m.clearReloadDrafts();
    window.dispatchEvent(new Event('pagehide'));
    expect(JSON.stringify(sessionStorage)).not.toContain('private');
    expect(m.leftImagesNotKept()).toEqual([]);
  });
});

describe("a task's words over a page that goes away", () => {
  const KEY = 'agora.reloadDrafts.v1';
  const fresh = async () => { vi.resetModules(); const m = await import('./reloadDrafts'); copies.push(m); return m; };
  const task = (n: number) => JSON.stringify(['task-editor', 'board', `t-${n}`]);
  const stored = () => JSON.parse(sessionStorage.getItem(KEY) ?? '{}') as Record<string, unknown>;
  afterEach(() => { sessionStorage.clear(); });

  it('keeps the open form and the closed ones, in memory again once asked for', async () => {
    const page = await fresh();
    page.keepDraft(task(1), { text: 'closed' });
    page.registerReloadDraft(task(2), () => ({ text: 'open' }));
    window.dispatchEvent(new Event('pagehide'));
    const next = await fresh();
    expect(next.keptDraft(task(1))).toMatchObject({ text: 'closed' });
    expect(next.keptDraft(task(2))).toEqual({ text: 'open' });
    // One copy: what is sent or cancelled from here on cannot come back from the record.
    expect(sessionStorage.getItem(KEY)).toBeNull();
    next.keepDraft(task(1), undefined);
    window.dispatchEvent(new Event('pagehide'));
    expect(Object.keys(stored())).toEqual([task(2)]);
  });

  it('is written again when the page goes a second time and only another task was looked at', async () => {
    sessionStorage.setItem(KEY, JSON.stringify({ [task(1)]: { text: 'half a task' } }));
    const page = await fresh();
    expect(page.keptDraft(task(2))).toBeUndefined();
    window.dispatchEvent(new Event('pagehide'));
    expect(stored()[task(1)]).toMatchObject({ text: 'half a task' });
  });

  it('keeps ten closed ones at most, the newest, and none of the chats give way for them', async () => {
    const page = await fresh();
    for (let i = 0; i < 10; i++) page.keepLeftDraft(`prompt:${i}`, { text: 'chat' });
    for (let i = 0; i < 12; i++) page.keepDraft(task(i), { text: 'task' });
    window.dispatchEvent(new Event('pagehide'));
    const keys = Object.keys(stored());
    expect(keys.filter((k) => k.startsWith('prompt:'))).toHaveLength(10);
    expect(keys.filter((k) => !k.startsWith('prompt:'))).toEqual(Array.from({ length: 10 }, (_, i) => task(i + 2)));
  });

  it('keeps nothing of it after Lock or for another person', async () => {
    const page = await fresh();
    page.setDraftOwner('hub', 'ada');
    page.keepDraft(task(1), { text: 'hers' });
    window.dispatchEvent(new Event('pagehide'));
    const next = await fresh();
    const record = sessionStorage.getItem(KEY)!;
    page.clearReloadDrafts();
    sessionStorage.setItem(KEY, record);
    sessionStorage.setItem(KEY + '.owner', JSON.stringify(['hub', 'ada']));
    next.setDraftOwner('hub', 'bob');
    expect(next.keptDraft(task(1))).toBeUndefined();
    next.keepDraft(task(1), { text: 'his' });
    next.clearReloadDrafts();
    window.dispatchEvent(new Event('pagehide'));
    expect(sessionStorage.getItem(KEY)).toBeNull();
  });

  it('gives closed task drafts up last, before the words of an open chat', async () => {
    const page = await fresh();
    page.keepDraft(task(1), { text: 'closed' });
    page.registerReloadDraft('prompt:a', () => ({ text: 'open chat' }));
    const put = Storage.prototype.setItem;
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, k: string, v: string) {
      if (v.includes('task-editor')) throw new Error('full');
      put.call(this, k, v);
    });
    window.dispatchEvent(new Event('pagehide'));
    expect(stored()).toEqual({ 'prompt:a': { text: 'open chat' } });
  });
});
