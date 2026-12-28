// @vitest-environment jsdom
// ADR-0172 build step 3 (t-6009): the empty GitHub tab's connect through a machine's own gh login, and a connected tab's read-only label.
import { ProjectGitHubContext } from './boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import type { Device } from '../net/approval';
import { GH_READ_CAPABILITY, projectGitHubConnectMessage } from '../net/githubConnect';
import { CommandError, type CommandBody } from '../net/live';
import type { MachineModel } from '../net/view';
import { GitHubConnect } from './GitHubConnect';
import { ProjectGitHub } from './ProjectGitHub';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
let device: Device;
beforeEach(async () => {
  setLanguage('en');
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  device = { id: 'web-me', keys: await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']), publicKeyHex: '' };
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

// Plans resolve as promises. Connect also signs asynchronously, so wait for the signed command before checking its result.
const settle = async () => { await act(async () => {}); };
const waitForConnect = async (sent: () => boolean) => {
  await act(async () => { await vi.waitUntil(sent); });
};
const text = () => host.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...host.querySelectorAll('button')].find((b) => name.test(b.textContent?.replace(/[⁨⁩]/g, '') ?? '')) as HTMLButtonElement | undefined;
const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: [GH_READ_CAPABILITY], ...over,
});
const machines = [m('laptop'), m('server'), m('bare'), m('mac', { capabilities: [] })];
type Answer = agora.v1.CommandOk.$Properties | CommandError;

function show(plans: Record<string, Answer>, opts: { owner?: boolean; page?: agora.v1.ProjectGitHubResult.$Properties; connect?: Answer } = {}) {
  let page: agora.v1.ProjectGitHubResult.$Properties = opts.page ?? {};
  const command = vi.fn(async (node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
    if (body.projectGithubGet) return { projectGithub: page };
    const answer = body.projectGithubConnectPlan ? plans[node] : body.projectGithubConnect ? opts.connect : undefined;
    if (answer instanceof CommandError) throw answer;
    if (body.projectGithubConnect) page = { summary: { repository: 'acme/shop', repositoryId: 7, checkedAtMs: 0 }, readOnly: true, nodeId: node, online: true };
    return answer ?? {};
  });
  act(() => root.render(<ProjectGitHubContext.Provider value={{ command, live: true, device, machines, owner: opts.owner ?? true }}>
    <ProjectGitHub projectId="id:shop" folderNodes={['laptop', 'server', 'bare', 'mac', 'gone']} />
  </ProjectGitHubContext.Provider>));
  return command;
}

const ready = (repository: string, priv = true): Answer => ({ projectGithubConnectPlan: { repository, repositoryId: 7, private: priv } });

describe("the empty GitHub tab's connect", () => {
  it("asks each of the project's machines that offers it, and lists what each would read or why it cannot", async () => {
    const command = show({
      laptop: ready('acme/shop'),
      server: new CommandError('github.gh_logged_out'),
      bare: new CommandError('github.remote_not_github', { reason: 'none', host: '' }),
    });
    await settle();
    const asked = command.mock.calls.filter(([, b]) => b.projectGithubConnectPlan).map(([node, b]) => [node, b.projectGithubConnectPlan]);
    expect(asked).toEqual([['bare', { projectId: 'id:shop' }], ['laptop', { projectId: 'id:shop' }], ['server', { projectId: 'id:shop' }]]);
    expect(text()).toContain('No GitHub repository connected');
    // A row offers Connect: the empty state says how in one line, and the list says the rest.
    expect(host.querySelector('.kit-empty__hint')?.textContent).toBe('Connect it below, or set up a GitHub App to act on GitHub as well.');
    expect(text()).toContain('acme/shop · private repository');
    expect(text()).toContain('The GitHub CLI on this machine is not logged in to github.com. Run gh auth login there');
    expect(host.querySelector('[data-github-connect-machine="bare"]')).toBeNull();
    expect(button(/^Connect with laptop's GitHub login$/)).toBeTruthy();
    expect(button(/server's GitHub login/)).toBeUndefined();
    expect(command.mock.calls.some(([, b]) => b.projectGithubConnect)).toBe(false);
  });

  it('signs exactly that machine, project and repository, sends it to that machine, and then shows the read-only tab', async () => {
    const command = show({ laptop: ready('acme/shop'), server: ready('acme/shop', false) }, { connect: { projectGithubConnected: { repository: 'acme/shop', repositoryId: 7, private: true } } });
    await settle();
    await act(async () => { button(/^Connect with server's GitHub login$/)!.click(); });
    await waitForConnect(() => command.mock.calls.some(([, body]) => !!body.projectGithubConnect));
    const [node, body] = command.mock.calls.find(([, b]) => b.projectGithubConnect)!;
    expect(node).toBe('server');
    const sent = body.projectGithubConnect!;
    expect(sent.projectId).toBe('id:shop');
    expect(sent.repository).toBe('acme/shop');
    const a = sent.authorization!;
    expect(a.deviceId).toBe('web-me');
    const signed = projectGitHubConnectMessage('server', 'id:shop', 'acme/shop', a.nonce!, Number(a.expiresAtMs));
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, signed as BufferSource)).toBe(true);
    expect(text()).toContain("Read through server's GitHub login, read only.");
    expect(host.querySelector('[data-github-connect]')).toBeNull();
  });

  it("says the machine's refusal in its words and keeps the list", async () => {
    const command = show({ laptop: ready('acme/shop') }, { connect: new CommandError('github.repository_mismatch', { repository: 'acme/other' }) });
    await settle();
    await act(async () => { button(/^Connect with laptop's GitHub login$/)!.click(); });
    await waitForConnect(() => command.mock.calls.some(([, body]) => !!body.projectGithubConnect));
    expect(host.querySelector('[role=alert]')?.textContent).toContain('points at acme/other, not the repository you chose. Nothing was connected.');
    expect(button(/^Connect with laptop's GitHub login$/)?.disabled).toBe(false);
  });

  it('offers to ask again after a plan asked too soon, and then asks again', async () => {
    const plans: Record<string, Answer> = { laptop: new CommandError('rate_limited', { limit: '6' }) };
    const command = show(plans);
    await settle();
    expect(text()).toContain('This machine was asked a few seconds ago.');
    plans.laptop = ready('acme/shop');
    await act(async () => { button(/^Ask again$/)!.click(); });
    await settle();
    expect(command.mock.calls.filter(([n, b]) => n === 'laptop' && b.projectGithubConnectPlan)).toHaveLength(2);
    expect(button(/^Connect with laptop's GitHub login$/)).toBeTruthy();
    expect(button(/^Ask again$/)).toBeUndefined();
  });

  it("is not offered outside the owner's window, and nobody is asked", async () => {
    const command = show({ laptop: ready('acme/shop') }, { owner: false });
    await settle();
    expect(host.querySelector('[data-github-connect]')).toBeNull();
    expect(command.mock.calls.some(([, b]) => b.projectGithubConnectPlan)).toBe(false);
    // No Connect here: the whole way, its commands shown as code.
    expect(text()).toContain('run gh auth login on that machine, then agora node github connect in the project');
    expect([...host.querySelectorAll('.kit-empty__hint code')].map((c) => c.textContent)).toEqual(['gh auth login', 'agora node github connect']);
  });

  it('shows nothing more when no machine would read a repository', async () => {
    show({ laptop: new CommandError('github.remote_not_github', { reason: 'none', host: '' }), server: new CommandError('github.remote_not_github', { reason: 'none', host: '' }), bare: new CommandError('github.remote_not_github', { reason: 'none', host: '' }) });
    await settle();
    expect(host.querySelector('[data-github-connect]')).toBeNull();
    expect(host.querySelectorAll('.kit-empty__hint code')).toHaveLength(2);
  });
});

describe('a connected tab', () => {
  it("names the machine whose gh login reads it, and says when that login stops working", async () => {
    show({}, { page: { summary: { repository: 'acme/shop', repositoryId: 7, checkedAtMs: Date.now(), state: agora.v1.GitHubPollState.GIT_HUB_POLL_STATE_UNAUTHORIZED }, readOnly: true, nodeId: 'laptop', online: true } });
    await settle();
    expect(text()).toContain("Read through laptop's GitHub login, read only.");
    expect(text()).toContain("laptop's GitHub login does not work. Run gh auth login there.");
  });

  it('says nothing of a gh login on a GitHub App binding, and offers no Disconnect there', async () => {
    show({}, { page: { summary: { repository: 'acme/shop', repositoryId: 7, checkedAtMs: Date.now() }, nodeId: 'laptop', online: true } });
    await settle();
    expect(text()).toContain('acme/shop');
    expect(host.querySelector('[data-github-read-only]')).toBeNull();
    expect(host.querySelector('[data-github-disconnect]')).toBeNull();
  });
});

// t-6435 (ADR-0172 decision 3): the owner's Disconnect of a read-only binding, asked first, sent to the machine that keeps it.
describe("a read-only tab's Disconnect", () => {
  const readOnly: agora.v1.ProjectGitHubResult.$Properties = { summary: { repository: 'acme/shop', repositoryId: 7, checkedAtMs: Date.now() }, readOnly: true, nodeId: 'server', online: true };
  const dialog = () => document.body.querySelector('[role=dialog]');
  const inDialog = (name: string) => [...(dialog()?.querySelectorAll('button') ?? [])].find((b) => b.textContent === name) as HTMLButtonElement | undefined;

  it('asks first; Keep it sends nothing, and Disconnect removes it on that machine and reads the tab again', async () => {
    const command = show({}, { page: readOnly });
    await settle();
    await act(async () => { button(/^Disconnect$/)!.click(); });
    expect(dialog()?.textContent?.replace(/[⁨⁩]/g, '')).toContain("Stop reading acme/shop with server's GitHub login?");
    expect(dialog()?.textContent).toContain('Nothing changes on GitHub, and you can connect it again.');
    // The safe answer has the focus.
    expect(document.activeElement?.textContent).toBe('Keep it');
    await act(async () => { inDialog('Keep it')!.click(); });
    expect(dialog()).toBeNull();
    expect(command.mock.calls.some(([, b]) => b.projectGithubDisconnect)).toBe(false);
    const reads = command.mock.calls.filter(([, b]) => b.projectGithubGet).length;
    await act(async () => { button(/^Disconnect$/)!.click(); });
    await act(async () => { inDialog('Disconnect')!.click(); });
    await settle();
    expect(command.mock.calls.filter(([, b]) => b.projectGithubDisconnect)).toEqual([['server', { projectGithubDisconnect: { projectId: 'id:shop' } }]]);
    expect(command.mock.calls.filter(([, b]) => b.projectGithubGet).length).toBeGreaterThan(reads);
  });

  it("says when the machine refused it, and is not offered outside the owner's window", async () => {
    const command = vi.fn(async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
      if (body.projectGithubGet) return { projectGithub: readOnly };
      throw new CommandError('node.offline');
    });
    act(() => root.render(<ProjectGitHubContext.Provider value={{ command, live: true, device, machines, owner: true }}>
      <ProjectGitHub projectId="id:shop" />
    </ProjectGitHubContext.Provider>));
    await settle();
    await act(async () => { button(/^Disconnect$/)!.click(); });
    await act(async () => { inDialog('Disconnect')!.click(); });
    await settle();
    expect(host.querySelector('[role=alert]')?.textContent).toBe('Could not disconnect. Try again.');
    expect(button(/^Disconnect$/)?.disabled).toBe(false);
    show({}, { page: readOnly, owner: false });
    await settle();
    expect(host.querySelector('[data-github-read-only]')).not.toBeNull();
    expect(host.querySelector('[data-github-disconnect]')).toBeNull();
  });

  it('ignores rapid double-click on Connect before re-render (F516932)', async () => {
    let connectCalls = 0;
    const command = vi.fn(async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
      if (body.projectGithubConnectPlan) return { projectGithubConnectPlan: { repository: 'acme/shop', private: false } };
      connectCalls++;
      return new Promise<never>(() => {});
    });
    act(() => root.render(<GitHubConnect projectId="id:shop" machines={[m('laptop')]} command={command} device={device} onConnected={() => {}} />));
    await settle();
    const btn = host.querySelector('[data-github-connect-machine="laptop"] button') as HTMLButtonElement;
    act(() => {
      btn.click();
      btn.click();
    });
    await waitForConnect(() => connectCalls > 0);
    expect(connectCalls).toBe(1);
  });

  it('resets sending state when projectId or machines change while connect is in flight (F516998)', async () => {
    let resolveConnect!: () => void;
    let connected = 0;
    const command = vi.fn(async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
      if (body.projectGithubConnectPlan) return { projectGithubConnectPlan: { repository: 'acme/shop', private: false } };
      await new Promise<void>((r) => { resolveConnect = r; });
      return {};
    });
    act(() => root.render(<GitHubConnect projectId="id:shop" machines={[m('laptop')]} command={command} device={device} onConnected={() => { connected++; }} />));
    await settle();
    const btn = host.querySelector('[data-github-connect-machine="laptop"] button') as HTMLButtonElement;
    act(() => { btn.click(); });
    await waitForConnect(() => typeof resolveConnect === 'function');
    expect(btn.disabled).toBe(true);

    act(() => root.render(<GitHubConnect projectId="id:other" machines={[m('laptop')]} command={command} device={device} onConnected={() => { connected++; }} />));
    await settle();
    await act(async () => { resolveConnect(); });
    await settle();

    const btn2 = host.querySelector('[data-github-connect-machine="laptop"] button') as HTMLButtonElement;
    expect(btn2.disabled).toBe(false);
    expect(connected).toBe(0);
  });

  it('clears disconnect busy state when live link drops and recovers while disconnect is in flight (F517000)', async () => {
    let rejectDisconnect!: (e: unknown) => void;
    const command = vi.fn(async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
      if (body.projectGithubGet) return { projectGithub: readOnly };
      if (body.projectGithubDisconnect) return await new Promise<never>((_, rej) => { rejectDisconnect = rej; });
      return {};
    });
    const render = async (live: boolean) => {
      act(() => root.render(<ProjectGitHubContext.Provider value={{ command, live, device, machines, owner: true }}>
        <ProjectGitHub projectId="id:shop" />
      </ProjectGitHubContext.Provider>));
      await settle();
    };

    await render(true);
    await act(async () => { button(/^Disconnect$/)!.click(); });
    await act(async () => { inDialog('Disconnect')!.click(); });
    await settle();
    expect(button(/^Disconnect$/)?.disabled).toBe(true);

    await render(false);
    await render(true);
    await act(async () => { rejectDisconnect(new Error('offline')); });
    await settle();

    expect(button(/^Disconnect$/)?.disabled).toBe(false);
    expect(host.querySelector('[role=alert]')).toBeNull();
  });
});
