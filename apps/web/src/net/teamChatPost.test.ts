// t-3741: the window's side of a person's Team chat post: it says only where and what, keeps the draft's key for a retry, counts bytes as
// the hub does, names each refusal in words, and remembers the posts it wrote so their rows say "You".
import { describe, expect, it, vi } from 'vitest';
import { isMine, postBytes, postErrorKey, setTeamChatPostAccess, teamChatPostAccess, TEAM_CHAT_MAX_BYTES } from './teamChatPost';

describe('a person\'s Team chat post (t-3741)', () => {
  it('sends the project, the agent and the text with the draft\'s key, and marks the post as this window\'s', async () => {
    const command = vi.fn(async () => ({ teamChatPosted: { messageId: 'tc-7', deliveredTo: 3 } }));
    const posted = await teamChatPostAccess(command).post('p1', '', 'hello all', 'key-1');
    expect(command).toHaveBeenCalledWith('', { teamChatPost: { projectId: 'p1', toAgentId: '', body: 'hello all' } }, 'key-1');
    expect(posted).toEqual({ messageId: 'tc-7', delivered: 3 });
    expect(isMine('tc-7')).toBe(true);
    expect([isMine('tc-8'), isMine(''), isMine(undefined)]).toEqual([false, false, false]);
  });

  it('refuses an answer of another kind and marks nothing', async () => {
    const command = vi.fn(async () => ({}));
    await expect(teamChatPostAccess(command).post('p1', 'a/x', 'hi', 'k')).rejects.toMatchObject({ code: 'protocol.invalid_message' });
  });

  it('counts UTF-8 bytes after trimming, as the hub does', () => {
    expect(postBytes('  hi \n')).toBe(2);
    expect(postBytes('é')).toBe(2);
    expect(postBytes('')).toBe(0);
    expect(postBytes('a'.repeat(TEAM_CHAT_MAX_BYTES))).toBe(TEAM_CHAT_MAX_BYTES);
  });

  it('names each refusal the hub gives, and any other plainly', () => {
    expect(['mesh.body_too_large', 'mesh.recipient_unknown', 'node.offline', 'protocol.capability_missing', 'rate.limited', 'auth.forbidden', 'store.failed', '']
      .map((c) => postErrorKey(c, { node_id: 'laptop' }))).toEqual(['team-chat-post-too-long', 'team-chat-post-gone', 'team-chat-post-offline', 'team-chat-post-old-machine',
      'team-chat-post-rate', 'team-chat-post-forbidden', 'team-chat-post-failed', 'team-chat-post-failed']);
    setTeamChatPostAccess(undefined);
  });

  it('forgets this window\'s own posts when the hub no longer offers posting (another hub counts its ids again from p-1)', async () => {
    const command = vi.fn(async () => ({ teamChatPosted: { messageId: 'p-1', deliveredTo: 1 } }));
    setTeamChatPostAccess(teamChatPostAccess(command));
    await teamChatPostAccess(command).post('p1', '', 'hi', 'k');
    expect(isMine('p-1')).toBe(true);
    setTeamChatPostAccess(undefined);
    expect(isMine('p-1')).toBe(false);
  });

  it('takes the window\'s own lost link for a post not sent, not for the agent\'s machine', () => {
    expect(postErrorKey('node.offline')).toBe('team-chat-post-failed');
    expect(postErrorKey('node.offline', { node_id: '' })).toBe('team-chat-post-failed');
  });
});
