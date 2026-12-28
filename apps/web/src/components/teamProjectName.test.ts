// @vitest-environment jsdom
import { afterEach, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import { chatRooms, projectNames } from '../net/chatRooms';
import { applyEvent, fromSnapshot, recentMessages, TEAM_CHANNEL, tiles } from '../net/view';
import { projectNames as projectListNames } from '../net/projectNames';
import { recipients } from './TeamChatComposer';
import { toName } from './TeamChatMailbox';
import { toLabel } from './TeamChat';

afterEach(() => { setLanguage('en'); });

it.each(['en', 'tr'] as const)('uses the same project in Projects and Team chat before and after an agent closes (%s, F519161)', (lang) => {
  setLanguage(lang);
  const projectId = 'github.com/o/repo#1';
  const agents = ['alpha/a', 'beta/b', 'beta/c'].map((agentId) => ({
    agentId, nodeId: agentId.split('/')[0]!, kind: 'fake-adapter', running: true,
  }));
  const v = fromSnapshot({
    pos: 1, agents,
    workspaces: ['alpha', 'beta'].map((nodeId) => ({
      nodeId, workspaceId: nodeId + '/w', projectId, path: '/p-' + nodeId, gitRoot: '/p-' + nodeId,
    })),
    agentWorkspaces: agents.map(({ agentId, nodeId }) => ({ agentId, workspaceId: nodeId + '/w' })),
  });
  applyEvent(v, 2, agora.v1.Event.create({ producerId: 'hub', seq: 2, atMs: 2000, personMessagePosted: {
    messageId: 'tc-1', projectId: 'github.com/O/Repo.git#1', personId: 'owner', personName: 'Deniz',
    toAgentId: '', body: 'Hello', deliveredTo: 3,
  } }));
  const expected = lang === 'en' ? 'Everyone in p-beta' : 'p-beta içindeki herkes';
  for (const running of [true, false]) {
    const beta = v.agents.get('beta/b')!;
    v.agents.set('beta/b', { ...beta, running });
    const fleet = tiles(v);
    expect(fleet.find((a) => a.id === 'beta/b')?.closed).toBe(!running);
    const post = recentMessages(v)[0]!;
    expect(post.to).toBe(TEAM_CHANNEL);
    const groups = recipients(fleet);
    expect({
      projects: projectListNames(fleet).get(projectId),
      rail: chatRooms(fleet, [post]).rooms[0]?.project,
      composer: groups[0]?.project,
      chip: groups[0]?.options[0]?.label,
      row: toName(post, fleet, projectNames(fleet)),
    }).toEqual({ projects: 'p-beta', rail: 'p-beta', composer: 'p-beta', chip: expected, row: expected });
    expect(toLabel(post)).toContain('p-beta');
  }
});
