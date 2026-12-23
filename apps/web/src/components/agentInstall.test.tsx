// @vitest-environment jsdom
// ADR-0142: "Install on this machine". The list says how each agent stands and offers Install or Update only where it helps; the dialog shows
// the machine's own plan, signs only a plan whose hash the window computed from the fields shown, and says how the install ended.
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { actionBytes, type InstallAction, type InstallFinished, type InstallPlan, type Package } from '../net/agentInstall';
import { InstallDialog, InstallList, type InstallActions } from './AgentInstall';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const unhex = (s: string) => new Uint8Array((s.match(/../g) ?? []).map((x) => parseInt(x, 16)));
const fixture = JSON.parse(readFileSync('../../schema/fixtures/signing/agent-install-v1.json', 'utf8')) as { cases: { action: Record<string, unknown>; action_hash: string }[] };
const c = fixture.cases[0]!;
const a = c.action;
// The first vector: OpenCode 1.4.2 on machine `laptop`, with the hash the node computed.
const PLAN: InstallPlan = {
  action: {
    nodeId: a.node_id, name: a.name, display: a.display, version: a.version, installedVersion: a.installed_version, change: a.change,
    installer: a.installer, platform: a.platform, url: a.url, sha256: a.sha256, archivePath: a.archive_path, publisher: a.publisher,
    publisherKey: a.publisher_key, signatureKey: a.signature_key, targetDir: a.target_dir, launcher: a.launcher, listVersion: a.list_version,
    verifyArgs: a.verify_args, archiveRoot: '', files: [],
  } as InstallAction,
  hash: unhex(c.action_hash),
};
// ADR-0142 Amendment C: the second set's first vector, a tree for Codex 0.175.0 on `laptop`.
const tree2 = (JSON.parse(readFileSync('../../schema/fixtures/signing/agent-install-v2.json', 'utf8')) as typeof fixture).cases[0]!;
const t2 = tree2.action;
const TREE: InstallPlan = {
  action: {
    nodeId: t2.node_id, name: t2.name, display: t2.display, version: t2.version, installedVersion: t2.installed_version, change: t2.change,
    installer: t2.installer, platform: t2.platform, url: t2.url, sha256: t2.sha256, archivePath: t2.archive_path, publisher: t2.publisher,
    publisherKey: t2.publisher_key, signatureKey: t2.signature_key, targetDir: t2.target_dir, launcher: t2.launcher, listVersion: t2.list_version,
    verifyArgs: t2.verify_args, archiveRoot: t2.archive_root, files: t2.files,
  } as InstallAction,
  hash: unhex(tree2.action_hash),
};
const MACHINE = { id: 'laptop', name: 'laptop' };
const pkg = (name: string, state: string, over: Partial<Package> = {}): Package => ({
  name, display: name, publisher: 'example', version: '1.4.2', installedVersion: '', state, yours: false, changelog: '', kept: [], ...over,
});

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
/** The dialog checks the plan's hash with WebCrypto, which can take more than one tick under load: wait for what should show. */
const until = async (shown: string) => { for (let i = 0; i < 100 && !text().includes(shown); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;

describe('installing an agent from the window', () => {
  it('lists the machine\'s agents and offers Install or Update only where it helps', async () => {
    const actions: InstallActions = {
      list: async () => [pkg('opencode', 'missing'), pkg('codex', 'outdated', { installedVersion: '0.8.0' }), pkg('claude', 'installed'), pkg('gemini', 'not-offered')],
      plan: async () => PLAN,
      install: async () => 'install-1',
    };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    const shown = text();
    expect(shown).toContain('Install on this machine');
    expect(shown).toContain('Not installed');
    expect(shown).toContain('0.8.0 installed');
    expect(shown).toContain('Not for this machine');
    const buttons = [...document.querySelectorAll('button')].map((b) => b.textContent);
    expect(buttons).toEqual(['Install', 'Update']);
  });

  it('returns to the install list when a refresh removes the opener', async () => {
    let offered = [pkg('opencode', 'missing')];
    const actions: InstallActions = {
      list: async () => offered,
      plan: async () => PLAN,
      install: async () => 'install-1',
    };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} reload={0} />));
    await settle();
    const opener = button(/^Install$/)!;
    opener.focus();
    act(() => opener.click());
    await settle();
    offered = [pkg('opencode', 'installed')];
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} reload={1} />));
    await settle();
    expect(opener.isConnected).toBe(false);
    expect(document.querySelector('.install-dialog')).not.toBeNull();
    act(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    expect(document.querySelector('.install-dialog')).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('section')));
  });

  it('never says an install may have started, or that nothing was installed, when only the list or the plan could not be read (t-13602)', async () => {
    const offline = Object.assign(new Error('offline'), { code: 'node.offline', params: { node_id: 'n1' } });
    act(() => root.render(<InstallList machine={MACHINE} actions={{ list: async () => { throw offline; }, plan: async () => PLAN, install: vi.fn() }} finished={[]} />));
    await settle();
    expect(text()).not.toContain('may have started');
    expect(text()).not.toContain('Nothing was installed');
    act(() => root.render(<p />));
    const install = vi.fn();
    act(() => root.render(<InstallList machine={MACHINE} actions={{ list: async () => [pkg(PLAN.action.name, 'missing')], plan: async () => { throw offline; }, install }} finished={[]} />));
    await settle();
    act(() => button(/^Install$/)!.click());
    await settle(); await settle();
    expect(text()).toContain(t('install-err-other'));
    expect(text()).not.toContain('may have started');
    expect(text()).not.toContain('Nothing was installed');
    expect(install).not.toHaveBeenCalled();
  });

  it('labels a personal install and explains what new agents will use before confirmation', async () => {
    const actions: InstallActions = {
      list: async () => [pkg(PLAN.action.name, 'missing', { yours: true })], plan: async () => PLAN, install: vi.fn(),
    };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    expect(text()).toContain('Installed by you');
    expect(text()).toContain('Offered version 1.4.2');
    expect(text()).not.toContain('Not installed');
    act(() => button(/^Install$/)!.click());
    await until('New agents will use');
    expect(text()).toContain('may be older');
    expect(actions.install).not.toHaveBeenCalled();
  });

  it('checks a personal copy again before confirming a downgrade', async () => {
    const readVersion = vi.fn(async () => '99.10.0');
    const actions: InstallActions = {
      list: async () => [pkg(PLAN.action.name, 'missing', { yours: true })],
      readVersion, plan: async () => PLAN, install: vi.fn(),
    };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    expect(readVersion).not.toHaveBeenCalled();
    act(() => button(/^Read version$/)!.click());
    await until('99.10.0');
    act(() => button(/^Install$/)!.click());
    await until('The offered version is older');
    expect(readVersion).toHaveBeenCalledTimes(2);
    expect(readVersion).toHaveBeenCalledWith(MACHINE.id, PLAN.action.name);
    expect(actions.install).not.toHaveBeenCalled();
  });

  it('offers going back where the list names a version below the installed one, and names that version in the plan and the send', async () => {
    const back = { ...PLAN.action, name: 'codex', version: '0.8.0', installedVersion: '0.9.0', change: 4 };
    const backPlan: InstallPlan = { action: back, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(back) as BufferSource)) };
    const plan = vi.fn(async () => backPlan);
    const install = vi.fn(async () => 'install-9');
    const actions: InstallActions = { list: async () => [pkg('codex', 'newer', { version: '0.8.0', installedVersion: '0.9.0' })], plan, install };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    act(() => button(/^Go back to 0\.8\.0$/)!.click());
    await settle();
    expect(plan).toHaveBeenCalledWith('laptop', 'codex', '0.8.0');
    for (let i = 0; i < 100 && !text().includes('Goes to'); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    expect(text()).toContain('Go back to');
    expect(text()).toContain('0.9.0 → 0.8.0');
    const inDialog = [...document.querySelectorAll('[role=alertdialog] button')].find((b) => b.textContent === 'Go back to 0.8.0') as HTMLButtonElement;
    act(() => inDialog.click());
    await settle();
    expect(install).toHaveBeenCalledWith('laptop', backPlan, '0.8.0');
  });

  it('offers going back to a version the machine keeps, shows it as kept with no source, and names it in the plan and the send', async () => {
    const kept = { ...PLAN.action, version: '1.3.0', installedVersion: '1.4.2', change: 4, installer: 'kept', url: '', archivePath: '', signatureKey: '',
      targetDir: '/home/a/.agora/agents/opencode/1.3.0' };
    const keptPlan: InstallPlan = { action: kept, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(kept) as BufferSource)) };
    const plan = vi.fn(async () => keptPlan);
    const install = vi.fn(async () => 'install-3');
    const actions: InstallActions = { list: async () => [pkg('opencode', 'installed', { installedVersion: '1.4.2', kept: ['1.3.0'] }), pkg('codex', 'installed', { installedVersion: '1.4.2' })], plan, install };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    // One button, on the entry that keeps a version.
    expect([...document.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Go back to 1.3.0']);
    act(() => button(/^Go back to 1\.3\.0$/)!.click());
    await until('Goes to');
    expect(plan).toHaveBeenCalledWith('laptop', 'opencode', '1.3.0');
    const shown = text();
    expect(shown).toContain('1.4.2 → 1.3.0');
    expect(shown).toContain('kept on this machine from an earlier install');
    expect(shown).toContain('without downloading anything');
    expect(shown).toContain('its checksum as the machine reads it now');
    const inDialog = [...document.querySelectorAll('[role=alertdialog] button')].find((b) => b.textContent === 'Go back to 1.3.0') as HTMLButtonElement;
    act(() => inDialog.click());
    await settle();
    expect(install).toHaveBeenCalledWith('laptop', keptPlan, '1.3.0');
  });

  it('never shows a plan for another version than the one asked to go back to, and offers no going back from a broken install', async () => {
    const other = { ...PLAN.action, version: '1.2.0', installedVersion: '1.4.2', change: 4, installer: 'kept', url: '' };
    const otherPlan: InstallPlan = { action: other, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(other) as BufferSource)) };
    const install = vi.fn(async () => 'x');
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('opencode', 'installed', { kept: ['1.3.0'] })} goBack="1.3.0"
      actions={{ list: async () => [], plan: async () => otherPlan, install }} finished={[]} onClose={() => {}} />));
    await until('does not match its own summary');
    expect(button(/^Go back to/)).toBeUndefined();
    act(() => root.render(<InstallList machine={MACHINE} actions={{ list: async () => [pkg('opencode', 'broken', { kept: ['1.3.0'] })], plan: async () => PLAN, install }} finished={[]} />));
    await settle();
    expect(button(/^Go back to/)).toBeUndefined();
    expect(install).not.toHaveBeenCalled();
  });

  it('shows the machine\'s plan, signs it, and says how it ended', async () => {
    const install = vi.fn(async () => 'install-7');
    const actions: InstallActions = { list: async () => [], plan: async () => PLAN, install };
    const render = (finished: InstallFinished[]) =>
      act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('opencode', 'missing', { display: 'OpenCode' })} actions={actions} finished={finished} onClose={() => {}} />));
    render([]);
    await until('Goes to');
    const shown = text();
    expect(shown).toContain('Install OpenCode on laptop?');
    expect(shown).toContain('downloads.example.org');
    expect(shown).toContain('/home/a/.agora/agents/opencode/1.4.2');
    expect(shown).toContain('its checksum from the signed list');
    // The safe answer has the focus.
    expect(document.activeElement?.textContent).toBe('Not now');
    act(() => button(/^Install$/)!.click());
    await settle();
    expect(install).toHaveBeenCalledWith('laptop', PLAN, '');
    expect(text()).toContain('Installing on laptop');
    render([{ node: 'laptop', installId: 'install-7', name: 'opencode', version: '1.4.2', previous: '', code: '', detail: '' }]);
    expect(text()).toContain('Installed OpenCode 1.4.2.');
    render([{ node: 'laptop', installId: 'install-7', name: 'opencode', version: '1.4.2', previous: '', code: 'agent.install.checksum_mismatch', detail: 'sha256' }]);
    expect(text()).toContain('not the one the list names');
  });

  // ADR-0142 Amendment C: a folder of files says how many and which one runs, and lists every one on request, before it is signed.
  it('shows a tree\'s every file before it signs it', async () => {
    const install = vi.fn(async () => 'install-8');
    const actions: InstallActions = { list: async () => [], plan: async () => TREE, install };
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('codex', 'missing', { display: 'Codex' })} actions={actions} finished={[]} onClose={() => {}} />));
    await until('Files');
    expect(text()).toContain('4 files, run as bin/codex');
    const files = document.querySelector<HTMLDetailsElement>('[data-install-files]')!;
    expect(files.open).toBe(false);
    expect(files.querySelector('summary')!.textContent).toBe('Show all 4 files (from package/vendor/x86_64-unknown-linux-musl)');
    const rows = Array.from(files.querySelectorAll('li'), (li) => li.textContent);
    expect(rows).toEqual(['bin/codexprogram', 'codex-path/rgprogram', 'codex-package.json', 'codex-resources/voice/lib/libvoice.so.1']);
    act(() => button(/^Install$/)!.click());
    await settle();
    expect(install).toHaveBeenCalledWith('laptop', TREE, '');
  });

  it('never signs a plan whose fields do not hash to what the machine sent', async () => {
    const install = vi.fn(async () => 'x');
    const forged: InstallPlan = { action: { ...PLAN.action, url: 'https://evil.example/agent' }, hash: PLAN.hash };
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('opencode', 'missing')} actions={{ list: async () => [], plan: async () => forged, install }} finished={[]} onClose={() => {}} />));
    await until('does not match its own summary');
    expect(text()).toContain('does not match its own summary');
    expect(button(/^Install$/)).toBeUndefined();
    expect(install).not.toHaveBeenCalled();
  });

  it('words a refusal', async () => {
    const actions: InstallActions = { list: async () => [], plan: async () => PLAN, install: async () => { throw { code: 'agent.install.approval_mismatch' }; } };
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('opencode', 'missing')} actions={actions} finished={[]} onClose={() => {}} />));
    await until('Goes to');
    act(() => button(/^Install$/)!.click());
    await settle();
    expect(text()).toContain('Something changed on the machine since you looked');
  });

  it('offers Install on the card of an agent that is not installed and is on the machine\'s list (M2.9), with the same plan', async () => {
    const { AgentsSettings } = await import('./AgentsSettings');
    const { demoSettingsKinds } = await import('../fixtures');
    localStorage.clear();
    const plan = vi.fn(async () => PLAN);
    const actions: InstallActions = {
      // goose is on the list and can be installed; Kiro is on it but not for this machine; opencode is not on it at all.
      list: async () => [pkg('registry-goose', 'missing'), pkg('registry-kiro', 'not-offered')],
      plan,
      install: async () => 'install-1',
    };
    const machine = { id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: Date.now(), capabilities: ['agents.install'] };
    act(() => root.render(<AgentsSettings machines={[machine]} loadKinds={async () => demoSettingsKinds} installs={actions} installsFinished={[]} />));
    await settle();
    await settle();
    const card = (title: string) => [...document.querySelectorAll('.set-kind')].find((c) => c.querySelector('.set-kind__title')?.textContent === title)!;
    // First in the caption, so a collapsed card cut short at its width still shows it.
    expect(card('goose').querySelector('.set-kind__caption')?.textContent?.startsWith("On this machine's list")).toBe(true);
    const install = [...card('goose').querySelectorAll('button')].find((b) => b.textContent === 'Install') as HTMLButtonElement;
    expect(install).toBeDefined();
    for (const other of ['Kiro CLI', 'opencode']) {
      expect([...card(other).querySelectorAll('button')].some((b) => b.textContent === 'Install'), other).toBe(false);
      expect(card(other).querySelector('.set-kind__caption')?.textContent).not.toContain("On this machine's list");
    }
    act(() => install.click());
    await settle();
    expect(plan).toHaveBeenCalledWith('laptop', 'registry-goose', '');
    await until('Install');
    expect(document.querySelector('[role=alertdialog]')).not.toBeNull();
    act(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    await vi.waitFor(() => expect(document.activeElement).toBe(install));
  });

  it('ignores a stale plan response when the package changes before it resolves (F516904)', async () => {
    let resolveAlpha!: (p: InstallPlan) => void;
    let resolveBeta!: (p: InstallPlan) => void;
    const alphaPkg = pkg(PLAN.action.name, 'missing', { version: PLAN.action.version });
    const betaPkg = pkg(TREE.action.name, 'missing', { version: TREE.action.version });
    const actions: InstallActions = {
      list: async () => [],
      plan: (_node, name) => new Promise((r) => {
        if (name === PLAN.action.name) resolveAlpha = r;
        else resolveBeta = r;
      }),
      install: async () => 'install-1',
    };
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={alphaPkg} actions={actions} finished={[]} onClose={() => {}} />));
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={betaPkg} actions={actions} finished={[]} onClose={() => {}} />));
    await act(async () => { resolveBeta(TREE); await settle(); });
    await until(TREE.action.version);
    await act(async () => { resolveAlpha(PLAN); await settle(); });
    expect(text()).toContain(TREE.action.version);
    expect(text()).not.toContain(PLAN.action.version);
  });

  it('ignores double-clicks on PersonalVersion read button before re-render (F516948)', async () => {
    let resolveRead!: (v: string) => void;
    const readVersion = vi.fn(() => new Promise<string>((r) => { resolveRead = r; }));
    const actions: InstallActions = {
      list: vi.fn(async () => [{
        name: 'claude',
        display: 'Claude',
        publisher: 'Anthropic',
        yours: true,
        state: 'missing',
        version: '1.0.0',
        installedVersion: '',
        kept: [],
      } as never]),
      readVersion,
      plan: vi.fn(),
      install: vi.fn(),
    };
    act(() => root.render(<InstallList machine={MACHINE} actions={actions} finished={[]} />));
    await settle();
    const btn = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes(t('install-read-version'))) as HTMLButtonElement;
    await act(async () => {
      btn.click();
      btn.click();
    });
    expect(readVersion).toHaveBeenCalledTimes(1);
    expect(btn.disabled).toBe(true);
    await act(async () => { resolveRead('1.2.3'); });
    expect(btn.disabled).toBe(false);
    expect(host.textContent).toContain('1.2.3');
  });

  it('clears previous machine list and failure when machine.id changes (F516988)', async () => {
    let resolveB!: (l: Package[]) => void;
    const actions: InstallActions = {
      list: vi.fn((node: string) => {
        if (node === 'machineA') return Promise.resolve([pkg('alpha-pkg', 'missing')]);
        return new Promise<Package[]>((r) => { resolveB = r; });
      }),
      plan: vi.fn(),
      install: vi.fn(),
    };
    act(() => root.render(<InstallList machine={{ id: 'machineA', name: 'A' }} actions={actions} finished={[]} />));
    await settle();
    expect(text()).toContain('alpha-pkg');
    act(() => root.render(<InstallList machine={{ id: 'machineB', name: 'B' }} actions={actions} finished={[]} />));
    expect(text()).not.toContain('alpha-pkg');
    await act(async () => { resolveB([pkg('beta-pkg', 'missing')]); await settle(); });
    expect(text()).toContain('beta-pkg');
  });

  it('resets InstallDialog busy and ignores stale install() when pkg.name changes in flight (F517026)', async () => {
    const codexAction = { ...PLAN.action, name: 'codex', display: 'Codex' };
    const codexPlan: InstallPlan = {
      action: codexAction,
      hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(codexAction) as BufferSource)),
    };
    let resolveInst!: (id: string) => void;
    const actions: InstallActions = {
      list: async () => [],
      plan: async (_n, name) => (name === 'opencode' ? PLAN : codexPlan),
      install: () => new Promise<string>((res) => { resolveInst = res; }),
    };
    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('opencode', 'missing')} actions={actions} finished={[]} onClose={() => {}} />));
    await until('Goes to');
    await act(async () => { button(/^Install$/)!.click(); });
    expect(button(/^Install$/)!.disabled).toBe(true);

    act(() => root.render(<InstallDialog machine={MACHINE} pkg={pkg('codex', 'missing')} actions={actions} finished={[]} onClose={() => {}} />));
    await until('Codex');
    for (let i = 0; i < 6 && !button(/^Install$/); i++) await settle();
    expect(button(/^Install$/)!.disabled).toBe(false);

    await act(async () => { resolveInst('inst-stale'); });
    expect(button(/^Close$/)).toBeUndefined();
    expect(button(/^Install$/)!.disabled).toBe(false);
  });
});
