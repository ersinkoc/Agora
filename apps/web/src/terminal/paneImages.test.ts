// ADR-0199 (t-11708): which agent panes take a pasted or dropped image, and where it goes.
import { describe, expect, it, vi } from 'vitest';
import { AGENT_ATTACH_CAPABILITY, CHAT_IMAGES_ONLY_CAPABILITY, composerImagesFor, paneImagesFor, safePrefix, type PaneMachine } from './paneImages';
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

// ADR-0199 step 2b: which chat composers take images.
describe('composerImagesFor', () => {
  const chat = (over: Partial<AgentTileModel> = {}) => agent({ terminal: false, kind: 'gemini-acp', ...over });
  it("sends a chat agent's images to its machine when its kind says acp", () => {
    expect(composerImagesFor(chat(), machines(), send, paste())).toEqual({ node: 'n1', agentId: 'agent-7', send, machine: 'laptop' });
    // The grant question's chat-agent set is keyed by the hub-wide id: the upload's node and id name the same agent (agent-249's N1).
    const t = composerImagesFor(chat(), machines(), send, paste());
    if (typeof t === 'string') throw new Error(t);
    expect(`${t?.node}/${t?.agentId}`).toBe(chat().id);
  });
  it('says when the machine takes images with no words (ADR-0199 Amendment B)', () => {
    const both = machines({ capabilities: [AGENT_ATTACH_CAPABILITY, CHAT_IMAGES_ONLY_CAPABILITY] });
    expect(composerImagesFor(chat(), both, send, paste())).toMatchObject({ wordless: true });
    expect(composerImagesFor(chat(), machines(), send, paste())).not.toHaveProperty('wordless');
    // Without `agent.attach.v1` there are no images at all, whatever else the machine offers.
    expect(composerImagesFor(chat(), machines({ capabilities: [CHAT_IMAGES_ONLY_CAPABILITY] }), send, paste())).toBe('machine');
  });
  it('offers none for a terminal agent, a path or none kind, an unlisted kind, a Shell, or a closed agent', () => {
    expect(composerImagesFor(agent(), machines(), send, paste())).toBeUndefined();
    expect(composerImagesFor(chat({ kind: 'claude-code' }), machines(), send, paste())).toBe('kind');
    expect(composerImagesFor(chat({ kind: 'wrongstack' }), machines(), send, paste())).toBe('kind');
    expect(composerImagesFor(chat({ kind: 'old' }), machines(), send, paste())).toBe('kind');
    expect(composerImagesFor(chat({ kind: 'unlisted' }), machines(), send, paste())).toBe('kind');
    expect(composerImagesFor(chat({ kind: 'shell' }), machines(), send, paste({ shell: { image: 'acp', prefix: '' } }))).toBeUndefined();
    expect(composerImagesFor(chat({ closed: true } as Partial<AgentTileModel>), machines(), send, paste())).toBeUndefined();
  });
  it('offers none on a machine without agent.attach.v1, away or unknown (never attachment ids a node would ignore)', () => {
    expect(composerImagesFor(chat(), machines({ capabilities: ['agent.restart.v1'] }), send, paste())).toBe('machine');
    expect(composerImagesFor(chat(), machines(), send, () => undefined)).toBeUndefined();
    expect(composerImagesFor(chat(), machines({ online: false }), send, paste())).toBeUndefined();
    expect(composerImagesFor(chat({ machineId: 'n2' }), machines(), send, paste())).toBeUndefined();
  });
  it("goes by the kind the agent runs in (hostKind) when it has one", () => {
    expect(composerImagesFor(chat({ kind: 'claude-code', hostKind: 'gemini-acp' } as Partial<AgentTileModel>), machines(), send, paste())).toBeDefined();
  });
});
