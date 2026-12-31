import { expect, it } from 'vitest';
import { directoryMessage, directoryReasonKey, resumeReasonKey, signDirectory } from './directory';
import { thisDevice } from './approval';
import { ROLE_REFUSAL } from './startRefusal';
import { t } from '../i18n';
import { applyEvent, emptyView, fromSnapshot, tiles, projectChoices } from './view';
import { machineKey } from '../model';
import { agora } from '../gen/agora.js';
it('binds selected directory, node, project, launch mode and identity confirmation in the signature', async () => {
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const a = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p');
  const verify = (path:string, separate=false, identity=false) => crypto.subtle.verify({name:'ECDSA',hash:'SHA-256'},device.keys.publicKey,a.signature as BufferSource,directoryMessage('node','launch',path,'codex','id:p',separate,identity,a.nonce,a.expiresAtMs) as BufferSource);
  expect(await verify('/selected')).toBe(true);expect(await verify('/elsewhere')).toBe(false);expect(await verify('/selected',true)).toBe(false);expect(await verify('/selected',false,true)).toBe(false);
  expect(new TextDecoder().decode(directoryMessage('n','launch','/p','k','id',false,false,'nonce',5))).toBe('directory-action-v1\0n\0launch\0/p\0k\0id\x000\x000\0nonce\x005');
});
it('keeps workspace binding through reload and identifies shared folders without inventing worktrees', () => {
  const v=emptyView();applyEvent(v,1,{producerId:'n',body:'nodeOnline',nodeOnline:{nodeId:'n',hostname:'Linux'}});
  applyEvent(v,2,{producerId:'n',body:'workspaceRegistered',workspaceRegistered:{workspaceId:'d',nodeId:'n',projectId:'id:p',path:'/selected',gitRoot:'/selected',filesChanged:2}});
  for (const [at,id] of [[3,'a'],[5,'b']] as const) {applyEvent(v,at,{producerId:'n',body:'agentWorkspaceBound',agentWorkspaceBound:{agentId:id,workspaceId:'d'}});applyEvent(v,at+1,{producerId:'n',body:'agentStarted',agentStarted:{agentId:id,nodeId:'n',projectId:'id:p',kind:'codex'}});}
  expect(v.worktrees.size).toBe(0);expect(tiles(v).every(a=>a.shared&&a.workspace==='/selected'&&a.projectId==='id:p')).toBe(true);expect(projectChoices(v)[0]?.path).toBe('/selected');
  const restored=fromSnapshot(agora.v1.Snapshot.create({pos:6,nodes:[{nodeId:'n',online:true}],workspaces:[{workspaceId:'n/d',nodeId:'n',path:'/selected',projectId:'id:p'}],agentWorkspaces:[{agentId:'n/a',workspaceId:'n/d'}],agents:[{agentId:'n/a',nodeId:'n',kind:'codex',running:true}]}));expect(tiles(restored)[0]?.workspace).toBe('/selected');
});

// The folder binding arrives before the next AgentStarted clears the previous worktree.
it.each([
  ['/notes', '', '', ''],
  ['/detached', '/detached', '', ''],
  ['/new', '/new', 'topic', 'topic'],
  ['/old', '/old', '', 'main'],
])('shows only a branch belonging to %s between binding and start, live and on reload', (path, gitRoot, branch, expected) => {
  const agent = { agentId: 'n/a', nodeId: 'n', worktreeId: 'n/wt', kind: 'codex', running: true };
  const old = { worktreeId: 'n/wt', path: '/old', branch: 'main' };
  const folder = { nodeId: 'n', path, gitRoot, branch };
  const live = fromSnapshot(agora.v1.Snapshot.create({ pos: 1, agents: [agent], worktrees: [old] }));
  expect(tiles(live)[0]?.worktree).toEqual({ path: '/old', branch: 'main' });
  applyEvent(live, 2, { producerId: 'n', body: 'workspaceRegistered', workspaceRegistered: { ...folder, workspaceId: 'd' } });
  applyEvent(live, 3, { producerId: 'n', body: 'agentWorkspaceBound', agentWorkspaceBound: { agentId: 'a', workspaceId: 'd' } });
  const reload = fromSnapshot(agora.v1.Snapshot.create({ pos: 3, agents: [agent], worktrees: [old],
    workspaces: [{ ...folder, workspaceId: 'n/d' }], agentWorkspaces: [{ agentId: 'n/a', workspaceId: 'n/d' }] }));
  for (const view of [live, reload]) {
    expect.soft(tiles(view)[0]?.worktree).toEqual({ path, branch: expected });
    applyEvent(view, 4, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'codex' } });
    expect(tiles(view)[0]?.worktree).toEqual({ path, branch });
  }
});

it('groups portable copies across machines by project without merging their sessions or folders', () => {
  const v = emptyView();
  let pos = 0;
  for (const [node, path] of [['ubuntu', '/srv/shop'], ['mac', '/Users/owner/shop']]) {
    applyEvent(v, ++pos, { producerId: node, body: 'nodeOnline', nodeOnline: { nodeId: node, hostname: node } });
    applyEvent(v, ++pos, { producerId: node, body: 'workspaceRegistered', workspaceRegistered: { workspaceId: 'folder', nodeId: node, projectId: 'id:shared', path } });
    applyEvent(v, ++pos, { producerId: node, body: 'agentWorkspaceBound', agentWorkspaceBound: { agentId: 'agent-1', workspaceId: 'folder' } });
    applyEvent(v, ++pos, { producerId: node, body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: node, projectId: 'id:shared', kind: 'codex' } });
  }
  const agents = tiles(v);
  expect(new Set(agents.map(a => a.projectId)).size).toBe(1);
  expect(new Set(agents.map(a => a.id)).size).toBe(2);
  expect(new Set(agents.map(a => a.workspace)).size).toBe(2);
  expect(agents.every(a => !a.shared)).toBe(true);
});

it('preserves distinct enrolled machine identities when their host names and local agent ids match', () => {
  const view = fromSnapshot(agora.v1.Snapshot.create({ pos: 1,
    nodes: [{ nodeId: 'laptop', hostname: 'same-host', online: true }, { nodeId: 'desktop', hostname: 'same-host', online: true }],
    workspaces: [{ workspaceId: 'laptop/d', nodeId: 'laptop', projectId: 'id:shared', path: '/one' },
      { workspaceId: 'desktop/d', nodeId: 'desktop', projectId: 'id:shared', path: '/two' }],
    agentWorkspaces: [{ agentId: 'laptop/agent-1', workspaceId: 'laptop/d' }, { agentId: 'desktop/agent-1', workspaceId: 'desktop/d' }],
    agents: [{ agentId: 'laptop/agent-1', nodeId: 'laptop', kind: 'codex', running: true },
      { agentId: 'desktop/agent-1', nodeId: 'desktop', kind: 'codex', running: true }],
  }));
  const agents = tiles(view);
  expect(new Set(agents.map(a => a.machine)).size).toBe(1);
  expect(new Set(agents.map(machineKey)).size).toBe(2);
  expect(agents.map(a => a.id)).toEqual(['laptop/agent-1', 'desktop/agent-1']);
  expect(agents.map(a => a.workspace)).toEqual(['/one', '/two']);
});
it('signs chosen launch options and the confirmed ones as separate length-prefixed lists (ADR-0059)', async () => {
  const { launchMessage } = await import('./directory');
  const { readFileSync } = await import('node:fs');
  const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/directory-action-v3.json', 'utf8')) as { cases: { name: string; node: string; path: string; kind: string; project: string; separate: boolean; identity_change: boolean; options: string[]; confirmed: string[]; nonce: string; expires: number; hex: string }[] };
  const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  for (const c of vectors.cases) expect(hex(launchMessage(c.node, c.path, c.kind, c.project, c.separate, c.identity_change, c.options, c.confirmed, c.nonce, c.expires)), c.name).toBe(c.hex);
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const a = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p', false, false, ['skip-permissions'], ['skip-permissions']);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(launchMessage('node', '/selected', 'codex', 'id:p', false, false, ['skip-permissions'], ['skip-permissions'], a.nonce, a.expiresAtMs))).toBe(true);
  expect(await verify(launchMessage('node', '/selected', 'codex', 'id:p', false, false, ['skip-permissions'], [], a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(directoryMessage('node', 'launch', '/selected', 'codex', 'id:p', false, false, a.nonce, a.expiresAtMs))).toBe(false);
  // One id `a,b` never signs like the two ids `a` and `b`.
  expect(hex(launchMessage('n', '/p', 'k', 'id', false, false, ['a,b'], [], 'x', 1))).not.toBe(hex(launchMessage('n', '/p', 'k', 'id', false, false, ['a', 'b'], [], 'x', 1)));
  // Without options a launch keeps the published v1 bytes.
  const plain = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p');
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, plain.signature as BufferSource, directoryMessage('node', 'launch', '/selected', 'codex', 'id:p', false, false, plain.nonce, plain.expiresAtMs) as BufferSource)).toBe(true);
});
it('carries the "does not ask" badge from the start event and the snapshot (ADR-0059)', () => {
  const v = emptyView();
  applyEvent(v, 1, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'codex', launchOptions: ['skip-permissions'], skipsPermissions: true } });
  applyEvent(v, 2, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'b', nodeId: 'n', kind: 'codex' } });
  const byId = new Map(tiles(v).map((t) => [t.id, t]));
  expect(byId.get('n/a')?.skipsPermissions).toBe(true);
  expect(byId.get('n/b')?.skipsPermissions).toBe(false);
  const restored = fromSnapshot(agora.v1.Snapshot.create({ pos: 3, nodes: [{ nodeId: 'n', online: true }], agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'codex', running: true, launchOptions: ['skip-permissions'], skipsPermissions: true }] }));
  expect(tiles(restored)[0]?.skipsPermissions).toBe(true);
});
it('says a device limited to other projects is refused, not that the folder or the start failed', () => {
  expect(directoryReasonKey('auth.forbidden')).toBe('start-directory-forbidden');
  expect(directoryReasonKey('approval.signature_invalid')).toBe('approval-not-trusted');
  expect(directoryReasonKey('protocol.capability_missing')).toBe('start-directory-unsupported');
  expect(directoryReasonKey('protocol.invalid_message')).toBe('start-directory-failed');
  expect(directoryReasonKey(undefined)).toBe('start-directory-failed');
  expect(resumeReasonKey('auth.forbidden')).toBe('resume-failed-forbidden');
});
it('says a folder signature that ran out is a clock that is off, never an untrusted device (t-2937)', () => {
  expect(directoryReasonKey('approval.expired')).toBe('approval-clock-off');
  expect(resumeReasonKey('approval.expired')).toBe('approval-clock-off');
  expect(t('approval-clock-off')).toContain('clock');
  expect(t('approval-clock-off')).not.toBe(t('approval-not-trusted'));
});
it('says the person\'s role, not a device limit, when the hub refused a folder or a resume for it (#1044)', () => {
  expect(directoryReasonKey(ROLE_REFUSAL)).toBe('start-directory-role');
  expect(resumeReasonKey(ROLE_REFUSAL)).toBe('resume-failed-role');
  for (const key of ['start-directory-role', 'resume-failed-role']) {
    expect(t(key)).toContain('Your role');
    expect(t(key)).not.toContain('device');
  }
});

it('signs chosen launch settings in the order sent (ADR-0066, directory-action-v4)', async () => {
  const { launchMessageV4 } = await import('./directory');
  const { readFileSync } = await import('node:fs');
  const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/directory-action-v4.json', 'utf8')) as { cases: { name: string; node: string; path: string; kind: string; project: string; separate: boolean; identity_change: boolean; options: string[]; confirmed: string[]; settings: [string, string][]; nonce: string; expires: number; hex: string }[] };
  const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  for (const c of vectors.cases) expect(hex(launchMessageV4(c.node, c.path, c.kind, c.project, c.separate, c.identity_change, c.options, c.confirmed, c.settings, c.nonce, c.expires)), c.name).toBe(c.hex);
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const a = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']]);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(launchMessageV4('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], a.nonce, a.expiresAtMs))).toBe(true);
  // Not valid for other settings, none (v1) or options only (v3).
  expect(await verify(launchMessageV4('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-terra']], a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(directoryMessage('node', 'launch', '/selected', 'codex', 'id:p', false, false, a.nonce, a.expiresAtMs))).toBe(false);
});

it('signs a picked session after the rest of the launch (ADR-0154, directory-action-v6)', async () => {
  const { launchMessageV6, launchMessageV5 } = await import('./directory');
  const { readFileSync } = await import('node:fs');
  const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/directory-action-v6.json', 'utf8')) as { cases: { name: string; node: string; path: string; kind: string; project: string; separate: boolean; identity_change: boolean; options: string[]; confirmed: string[]; settings: [string, string][]; account: string; session: string; nonce: string; expires: number; hex: string }[] };
  const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  expect(vectors.cases.length).toBeGreaterThanOrEqual(7);
  for (const c of vectors.cases) expect(hex(launchMessageV6(c.node, c.path, c.kind, c.project, c.separate, c.identity_change, c.options, c.confirmed, c.settings, c.account, c.session, c.nonce, c.expires)), c.name).toBe(c.hex);
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const session = '01a2335a-a458-7e32-96fc-14e39da685ba';
  const a = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p', false, false, [], [], [], '', session);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(launchMessageV6('node', '/selected', 'codex', 'id:p', false, false, [], [], [], '', session, a.nonce, a.expiresAtMs))).toBe(true);
  // Not valid for another session, with an account added, or without the session (v5, v1).
  expect(await verify(launchMessageV6('node', '/selected', 'codex', 'id:p', false, false, [], [], [], '', '01a23366-4373-7921-842f-9a81414008d1', a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(launchMessageV6('node', '/selected', 'codex', 'id:p', false, false, [], [], [], 'none', session, a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(launchMessageV5('node', '/selected', 'codex', 'id:p', false, false, [], [], [], '', a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(directoryMessage('node', 'launch', '/selected', 'codex', 'id:p', false, false, a.nonce, a.expiresAtMs))).toBe(false);
});

it('signs a chosen account after the rest of the launch (ADR-0134 decision 4, directory-action-v5)', async () => {
  const { launchMessageV5, launchMessageV4 } = await import('./directory');
  const { readFileSync } = await import('node:fs');
  const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/directory-action-v5.json', 'utf8')) as { cases: { name: string; node: string; path: string; kind: string; project: string; separate: boolean; identity_change: boolean; options: string[]; confirmed: string[]; settings: [string, string][]; account: string; nonce: string; expires: number; hex: string }[] };
  const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  expect(vectors.cases.length).toBeGreaterThanOrEqual(7);
  for (const c of vectors.cases) expect(hex(launchMessageV5(c.node, c.path, c.kind, c.project, c.separate, c.identity_change, c.options, c.confirmed, c.settings, c.account, c.nonce, c.expires)), c.name).toBe(c.hex);
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const account = 'acct-0123456789abcdef';
  const a = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], account);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(launchMessageV5('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], account, a.nonce, a.expiresAtMs))).toBe(true);
  // Not valid for another account, `none`, other settings, or without the account (v4).
  expect(await verify(launchMessageV5('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], 'acct-fedcba9876543210', a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(launchMessageV5('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], 'none', a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(launchMessageV5('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-terra']], account, a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(launchMessageV4('node', '/selected', 'codex', 'id:p', false, false, [], [], [['model', 'gpt-6.1-sol']], a.nonce, a.expiresAtMs))).toBe(false);
  // No account: signed exactly as before (v1 here).
  const plain = await signDirectory(device, 'node', 'launch', '/selected', 'codex', 'id:p');
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, plain.signature as BufferSource, directoryMessage('node', 'launch', '/selected', 'codex', 'id:p', false, false, plain.nonce, plain.expiresAtMs) as BufferSource)).toBe(true);
  // The list of accounts is the directory operation `accounts` for the kind.
  const list = await signDirectory(device, 'node', 'accounts', '', 'codex');
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, list.signature as BufferSource, directoryMessage('node', 'accounts', '', 'codex', '', false, false, list.nonce, list.expiresAtMs) as BufferSource)).toBe(true);
});

it('signs a workspace clean-up over its exact paths and flags (ADR-0064 decision 3, workspaces-clean-v1)', async () => {
  const { workspacesCleanMessage, signWorkspacesClean } = await import('./directory');
  const { readFileSync } = await import('node:fs');
  const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/workspaces-clean-v1.json', 'utf8')) as { cases: { name: string; node: string; paths: string[]; build_output_only: boolean; dry_run: boolean; nonce: string; expires: number; hex: string }[] };
  const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  for (const c of vectors.cases) expect(hex(workspacesCleanMessage(c.node, c.paths, c.build_output_only, c.dry_run, c.nonce, c.expires)), c.name).toBe(c.hex);
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const a = await signWorkspacesClean(device, 'node', ['/w/a', '/w/b'], false, false);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(workspacesCleanMessage('node', ['/w/a', '/w/b'], false, false, a.nonce, a.expiresAtMs))).toBe(true);
  // Not valid for another order, a path more, build output only, or a dry run.
  expect(await verify(workspacesCleanMessage('node', ['/w/b', '/w/a'], false, false, a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(workspacesCleanMessage('node', ['/w/a', '/w/b', '/w/c'], false, false, a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(workspacesCleanMessage('node', ['/w/a', '/w/b'], true, false, a.nonce, a.expiresAtMs))).toBe(false);
  expect(await verify(workspacesCleanMessage('node', ['/w/a', '/w/b'], false, true, a.nonce, a.expiresAtMs))).toBe(false);
  // The listing is signed as the directory operation `workspaces`.
  const l = await signDirectory(device, 'node', 'workspaces', '');
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, l.signature as BufferSource, directoryMessage('node', 'workspaces', '', '', '', false, false, l.nonce, l.expiresAtMs) as BufferSource)).toBe(true);
});

// t-6195 (#1269): the folder Browse falls back to, spelled as the machine spells paths, and which refusals say the folder is gone.
it('finds the folder a path is in on every machine, and tells a gone folder from other refusals', async () => {
  const { parentPath, folderGone } = await import('./directory');
  expect(parentPath('/work/old/deep')).toBe('/work/old');
  expect(parentPath('/work/old/')).toBe('/work');
  expect(parentPath('/work')).toBe('/');
  expect(parentPath('/')).toBe('');
  expect(parentPath('C:\\Users\\me\\old')).toBe('C:\\Users\\me');
  expect(parentPath('C:\\Users')).toBe('C:\\');
  expect(parentPath('C:\\')).toBe('');
  expect(parentPath('D:/work/x')).toBe('D:/work');
  expect(parentPath('relative')).toBe('');
  expect(folderGone({ code: 'protocol.invalid_message', params: { field: 'directory.path' } })).toBe(true);
  expect(folderGone({ code: 'protocol.invalid_message', params: { field: 'directory.protected' } })).toBe(false);
  expect(folderGone({ code: 'auth.forbidden', params: {} })).toBe(false);
  expect(folderGone(undefined)).toBe(false);
});
