// What the demo window (no hub) shows where a real one asks a machine: its Start window's kinds, machines and folders, and the workspace its
// agents work in.
import type { KindChoice } from './components/StartAgent';
import { loadedDemo } from './demoData';
import { demoDiff, demoFiles } from './demoWorkspace';
import type { AgentTileModel } from './model';
import { parentPath } from './net/directory';
import type { WorkspaceFiles } from './net/files';

// The development page's start window (no hub): between them the kinds show every part of it: earlier conversations (Claude Code has some,
// goose none in this folder, Aider's cannot be listed), accounts and settings (Codex), options, an untested one, and some that are missing.
const DEMO_SKIP = [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }];
export const DEMO_KINDS: KindChoice[] = [
  { kind: 'claude-code', name: 'Claude Code', installed: true, level: 3, sessions: true, options: DEMO_SKIP,
    settings: [{ id: 'model', label: 'setting-model', values: ['opus', 'sonnet', 'haiku'], defaultValue: 'sonnet' }, { id: 'effort', label: 'setting-effort', values: ['low', 'medium', 'high'], defaultValue: 'medium' }] },
  { kind: 'codex', name: 'Codex', installed: true, level: 2, accounts: true, sessions: true, options: DEMO_SKIP,
    settings: [{ id: 'model', label: 'setting-model', values: [], defaultValue: '' }, { id: 'effort', label: 'setting-effort', values: ['minimal', 'low', 'medium', 'high', 'xhigh'], defaultValue: 'medium' }] },
  { kind: 'shell', name: 'Shell', installed: true, level: 1 }, { kind: 'opencode', name: 'opencode', installed: true, level: 3, sessions: true },
  { kind: 'goose', name: 'goose', installed: true, level: 3, sessions: true }, { kind: 'aider', name: 'Aider', installed: true, level: 2, sessions: true }, { kind: 'cursor', name: 'Cursor CLI', installed: true, level: 2, options: DEMO_SKIP },
  { kind: 'registry-amp', name: 'Amp', installed: true, level: 3 }, { kind: 'gemini', name: 'Gemini CLI', installed: false, level: 2, program: 'gemini' },
  { kind: 'copilot', name: 'GitHub Copilot CLI', installed: false, level: 2, program: 'copilot' }, { kind: 'kiro', name: 'Kiro CLI', installed: false, level: 2, program: 'kiro-cli' },
];
// Its machines: one of each system, more than fit side by side (the list); `?demo-few-machines` has two (side by side).
export const demoStartMachines = () => (new URLSearchParams(window.location.search).has('demo-few-machines') ? loadedDemo().demoMachines : [...loadedDemo().demoMachines.map((m) => ({ ...m, online: true })),
  ...([['macbook', 'MacBook Pro', 'macos', 2], ['ubuntu', 'Ubuntu 24.04', 'linux', 5], ['studio', 'Mac Studio', 'macos', 0], ['office', 'Windows 11 (office desktop)', 'windows', 0]] as const)
    .map(([id, name, os, agentsRunning]) => ({ id, name, os, agentsRunning, online: true, lastSeenMs: Date.now() }))]);
export const demoStartProjects = () => [...loadedDemo().demoProjects,
  { node: 'macbook', projectId: 'p4', label: 'ios-app', path: '/Users/dev/Projects/ios-app' }, { node: 'macbook', projectId: 'p5', label: 'design-tokens', path: '/Users/dev/Projects/design-tokens' },
  { node: 'winpc', projectId: 'p6', label: 'desktop-client', path: 'C:\\Users\\dev\\source\\desktop-client' }, { node: 'office', projectId: 'p7', label: 'reports', path: 'D:\\Work\\reports' },
  { node: 'ubuntu', projectId: 'p8', label: 'api', path: '/srv/api' }];
const DEMO_FOLDERS: Record<string, string[]> = {
  '/Users/dev': ['Desktop', 'Documents', 'Downloads', 'Projects'], '/Users/dev/Projects': ['design-tokens', 'ios-app', 'website'], '/Users/dev/Projects/ios-app': ['App', 'Tests'], '/Users': ['dev', 'Shared'],
  'C:\\Users\\dev': ['Desktop', 'Documents', 'Downloads', 'source'], 'C:\\Users\\dev\\source': ['desktop-client', 'scripts'], 'C:\\Users\\dev\\source\\desktop-client': ['src', 'tests'], 'C:\\Users': ['dev', 'Public'], 'C:\\': ['Program Files', 'Users', 'Windows'],
  'D:\\Work\\reports': ['2025', '2026'], 'D:\\Work': ['archive', 'reports'], 'D:\\': ['Work'],
  '/': ['home', 'srv'], '/srv': ['api', 'ci', 'web'], '/srv/api': ['cmd', 'internal'],
};
export const demoListOn = async (node: string, path: string) => {
  const system = demoStartMachines().find((m) => m.id === node)?.os;
  const at = path || (system === 'macos' ? '/Users/dev' : system === 'windows' ? 'C:\\Users\\dev' : '');
  const names = DEMO_FOLDERS[at];
  return names ? { path: at, parent: parentPath(at), entries: names.map((name) => ({ name, isGit: /^(api|web|website|ios-app|design-tokens|desktop-client|reports)$/.test(name) })), truncated: false } : loadedDemo().demoList(at);
};
export const demoSessionsOf = async (kind: string) => {
  if (kind === 'aider') throw new Error('the demo machine does not answer');
  return kind === 'goose' ? [] : loadedDemo().demoSessions(Date.now());
};
// Its folders: docs has changed its project identity (a second choice under the folder), Downloads and notes are not Git folders.
export const demoInspect = async (path: string) => ({ path, projectId: 'demo', gitRoot: /\/(Downloads|notes)$/.test(path) ? '' : path, branch: 'main', portable: false,
  ...(path.endsWith('/docs') ? { previousProjectId: 'demo-before' } : {}) });

// The demo window (no hub): the login-fix workspace of the demo agents, so the review screen, the file browser and the tool panes can be
// seen and tested. Another demo workspace is a clean, empty folder.
export const demoLoadDiff = async (a: AgentTileModel, path?: string) => (a.workspaceRef?.id === 'login-fix' ? demoDiff(path) : '');
const emptyFiles: WorkspaceFiles = { list: async () => [], read: async () => { throw new Error('not found'); } };
export const demoFilesOf = (a: AgentTileModel) => (a.workspaceRef ? (a.workspaceRef.id === 'login-fix' ? demoFiles : emptyFiles) : undefined);
