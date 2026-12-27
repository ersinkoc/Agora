// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';

afterEach(() => {
  vi.doUnmock('./reloadDrafts');
  vi.resetModules();
  sessionStorage.clear();
});

it('the sign-in entry forgets stored drafts without loading the window’s draft store', async () => {
  const store = vi.fn(() => ({}));
  vi.doMock('./reloadDrafts', store);
  await import('../signInRoot');
  const { clearReloadDrafts } = await import('./clearReloadDrafts');
  sessionStorage.setItem('agora.reloadDrafts.v1', '{}');
  sessionStorage.setItem('agora.reloadDrafts.v1.owner', 'previous');
  clearReloadDrafts();
  expect(store).not.toHaveBeenCalled();
  expect(sessionStorage.getItem('agora.reloadDrafts.v1')).toBeNull();
  expect(sessionStorage.getItem('agora.reloadDrafts.v1.owner')).toBeNull();
});

it('after the window loads, the same sign-in cleanup forgets memory and storage before notifying readers', async () => {
  const { clearReloadDrafts } = await import('./clearReloadDrafts');
  const drafts = await import('./reloadDrafts');
  drafts.setDraftOwner('hub', 'previous');
  drafts.keepDraft('chat', { text: 'mine' });
  drafts.registerReloadDraft('prompt', () => ({ text: 'open' }));
  drafts.saveReloadDrafts();
  const before = drafts.draftsCleared();
  const seen = vi.fn(() => [drafts.keptDraft('chat'), sessionStorage.getItem('agora.reloadDrafts.v1'), sessionStorage.getItem('agora.reloadDrafts.v1.owner')]);
  const stop = drafts.onDraftMoved(seen);
  clearReloadDrafts();
  stop();
  expect(seen).toHaveBeenCalledTimes(1);
  expect(seen).toHaveReturnedWith([undefined, null, null]);
  expect(drafts.draftsCleared()).toBe(before + 1);
});
