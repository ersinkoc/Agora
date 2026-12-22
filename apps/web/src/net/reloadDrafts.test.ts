// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearReloadDrafts, draftBusy, draftMoved, registerReloadDraft, saveReloadDrafts, takeReloadDraft } from './reloadDrafts';

afterEach(() => { vi.restoreAllMocks(); clearReloadDrafts(); });

describe('keeping drafts during an update reload', () => {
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
