// ADR-0172 build step 3 (t-6009): the GitHub tab's connect through a machine's own gh login and a connected tab's read-only label, on
// demo data (#/gallery/github, also served by a production build). Nothing is sent anywhere: the plans and pages are answered here.
// The review surface for its screenshots (scripts/screenshots-github-connect.mjs); not part of the visual-regression baselines.
import { type ProjectGitHubContext } from './boardContexts';
import { useMemo } from 'react';
import type { agora } from '../gen/agora.js';
import type { Device } from '../net/approval';
import { GH_READ_CAPABILITY } from '../net/githubConnect';
import { CommandError, type CommandBody } from '../net/live';
import type { MachineModel } from '../net/view';
import type { ProjectGitHub } from './ProjectGitHub';

const device = { id: 'web-10a3e055eea9e45f', publicKeyHex: '', keys: undefined as unknown as CryptoKeyPair } satisfies Device;
const m = (id: string, name: string): MachineModel => ({ id, name, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0, capabilities: [GH_READ_CAPABILITY] });
const machines = [m('laptop', 'Laptop'), m('build', 'Build server'), m('mac', 'Mac mini')];
const folders = machines.map((x) => x.id);

const unbound = async (node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
  if (body.projectGithubGet) return { projectGithub: {} };
  if (body.projectGithubConnectPlan) {
    if (node === 'laptop') return { projectGithubConnectPlan: { repository: 'acme/shop', repositoryId: 7, private: true } };
    if (node === 'build') throw new CommandError('github.gh_logged_out');
    throw new CommandError('github.remote_not_github', { reason: 'host', host: 'gitlab.example.com' });
  }
  throw new CommandError('internal', { incident_id: 'demo' });
};

const ago = (minutes: number) => Date.now() - minutes * 60_000;
const connected = async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
  // t-6435: the owner's Disconnect is answered here too (the demo keeps showing the page).
  if (body.projectGithubDisconnect) return {};
  if (!body.projectGithubGet) throw new CommandError('internal', { incident_id: 'demo' });
  return { projectGithub: { readOnly: true, nodeId: 'laptop', online: true, summary: {
    repository: 'acme/shop', repositoryId: 7, checkedAtMs: ago(2),
    pullRequests: [
      { number: 412, title: 'Checkout: keep the basket when the session ends', checks: 1 },
      { number: 409, title: 'Search results load in pages of 50', draft: true, checks: 2 },
    ],
    issues: [
      { number: 418, title: 'Order emails show the wrong time zone' },
      { number: 401, title: 'Gift cards cannot be combined with a coupon' },
    ],
  } } };
};

type Views = { ProjectGitHub: typeof ProjectGitHub; ProjectGitHubContext: typeof ProjectGitHubContext };

function Panel({ ProjectGitHub, ProjectGitHubContext, command, label }: Views & { command: (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>; label: string }) {
  return <section aria-label={label} className="flex min-h-[26rem] flex-col rounded-m border border-line bg-surface-raised" data-github-demo={label}>
    <ProjectGitHubContext.Provider value={{ command, live: true, device, machines, owner: true }}>
      <ProjectGitHub projectId="github.com/acme/shop" folderNodes={folders} />
    </ProjectGitHubContext.Provider>
  </section>;
}

export function GitHubConnectDemo(views: Views) {
  // The initial read fails, including a second mount effect in Strict Mode. Try again opens the sample.
  const retry = useMemo(() => {
    let first = true;
    return async (node: string, body: CommandBody) => {
      if (first) {
        await Promise.resolve();
        first = false;
        throw new CommandError('internal', { incident_id: 'demo' });
      }
      return connected(node, body);
    };
  }, []);
  return <main className="mx-auto grid w-full max-w-5xl gap-6 p-6">
    <Panel {...views} command={unbound} label="connect" />
    <Panel {...views} command={connected} label="read-only" />
    <Panel {...views} command={retry} label="retry" />
  </main>;
}
