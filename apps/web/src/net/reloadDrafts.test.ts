// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearReloadDrafts, draftBusy, registerReloadDraft, saveReloadDrafts, takeReloadDraft } from './reloadDrafts';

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
