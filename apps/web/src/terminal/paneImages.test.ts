// ADR-0199 (t-11708): which agent panes take a pasted or dropped image, and where it goes.
import { describe, expect, it, vi } from 'vitest';
import { AGENT_ATTACH_CAPABILITY, paneImagesFor, safePrefix, type PaneMachine } from './paneImages';
import type { AgentTileModel } from '../model';

const agent = (over: Partial<AgentTileModel> = {}) => ({ id: 'n1/agent-7', name: 'claude · mint', kind: 'claude-code', machine: 'laptop', machineId: 'n1', ...over }) as AgentTileModel;
const machines = (over: Partial<PaneMachine> = {}) => new Map([['n1', { id: 'n1', name: 'laptop', os: 'linux', online: true, capabilities: [AGENT_ATTACH_CAPABILITY], ...over }]]);
const send = vi.fn();
const granted = vi.fn(() => () => {});
// The machine's `agent.kinds` answer, by kind (agent-24's shipped values: claude-code and codex `path`, wrongstack `none`, ACP kinds `acp`).
const kinds: Record<string, { image: string; prefix: string }> = { 'claude-code': { image: 'path', prefix: '' }, codex: { image: 'path', prefix: '' },
  wrongstack: { image: 'none', prefix: '' }, 'gemini-acp': { image: 'acp', prefix: '' }, shell: { image: 'path', prefix: '' }, old: { image: '', prefix: '' } };
const paste = (over: Record<string, { image: string; prefix: string }> = {}) => (_node: string, kind: string) => ({ ...kinds, ...over })[kind] ?? { image: '', prefix: '' };

describe('paneImagesFor', () => {
  it("sends a terminal agent's images to its machine, by the agent's own id there", () => {
    const p = paneImagesFor(agent(), machines(), send, granted, paste());
    expect(p).toMatchObject({ node: 'n1', agentId: 'agent-7', machine: 'laptop', windows: false, prefix: '', send });
    if (typeof p !== 'object') throw new Error('no target');
    p.onGranted(() => {});
    expect(granted).toHaveBeenCalledWith('n1', expect.any(Function));
  });

  it("quotes for Windows on a Windows machine, and puts the kind's prefix before the path", () => {
    expect(paneImagesFor(agent(), machines({ os: 'Windows 11' }), send, granted, paste())).toMatchObject({ windows: true });
    expect(paneImagesFor(agent(), machines(), send, granted, paste({ 'claude-code': { image: 'path', prefix: '@' } }))).toMatchObject({ prefix: '@' });
  });

  it("says why when the machine cannot take images yet, or the kind takes none", () => {
    expect(paneImagesFor(agent(), machines({ capabilities: ['agent.restart.v1'] }), send, granted, paste())).toBe('machine');
    expect(paneImagesFor(agent(), machines({ capabilities: undefined }), send, granted, paste())).toBe('machine');
    expect(paneImagesFor(agent(), machines(), send, granted, paste({ 'claude-code': { image: 'none', prefix: '' } }))).toBe('kind');
  });

  it('takes none for a chat agent (its composer does), an ended agent, or a machine that is away or unknown', () => {
    expect(paneImagesFor(agent({ terminal: false }), machines(), send, granted, paste())).toBeUndefined();
    expect(paneImagesFor(agent({ closed: true } as Partial<AgentTileModel>), machines(), send, granted, paste())).toBeUndefined();
    expect(paneImagesFor(agent(), machines({ online: false }), send, granted, paste())).toBeUndefined();
    expect(paneImagesFor(agent({ machineId: 'n2' }), machines(), send, granted, paste())).toBeUndefined();
  });

  it("reads an empty or unknown answer as none, and an ACP kind's terminal takes no path (rule a)", () => {
    expect(paneImagesFor(agent({ kind: 'old' }), machines(), send, granted, paste())).toBe('kind');
    expect(paneImagesFor(agent({ kind: 'not-listed' }), machines(), send, granted, paste())).toBe('kind');
    expect(paneImagesFor(agent({ kind: 'wrongstack' }), machines(), send, granted, paste())).toBe('kind');
    expect(paneImagesFor(agent({ kind: 'gemini-acp' }), machines(), send, granted, paste())).toBe('kind');
    expect(paneImagesFor(agent({ kind: 'codex' }), machines(), send, granted, paste())).toMatchObject({ prefix: '' });
    // Until the machine's kinds are read nothing is known, and nothing is said.
    expect(paneImagesFor(agent(), machines(), send, granted, () => undefined)).toBeUndefined();
  });

  it('types a prefix only when it is short and plain (rule b)', () => {
    for (const bad of [';reboot;', '`', '$HOME', 'a|b', 'a b', '123456789', '\n', 'a\\b', '\u00e9', '']) {
      expect(safePrefix(bad), bad).toBe('');
      expect(paneImagesFor(agent(), machines(), send, granted, paste({ 'claude-code': { image: 'path', prefix: bad } })), bad).toMatchObject({ prefix: '' });
    }
    for (const ok of ['@', '#', 'img/', 'a.b_c-d', '12345678']) expect(safePrefix(ok), ok).toBe(ok);
    expect(safePrefix(undefined)).toBe('');
  });

  it("never types a path into a Shell's pane, even one an agent runs inside, whatever the hub says of `shell` (rule c)", () => {
    expect(paneImagesFor(agent({ kind: 'shell' }), machines(), send, granted, paste())).toBeUndefined();
    expect(paneImagesFor(agent({ kind: 'claude-code', hostKind: 'shell' } as Partial<AgentTileModel>), machines(), send, granted, paste())).toBeUndefined();
  });
});
