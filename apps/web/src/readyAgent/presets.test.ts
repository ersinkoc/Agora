// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentTileModel } from '../model';
import { clearInstructions, instructionWaiting, notSent, queueInstruction, readyStarted, READY_WAIT_MS, settleInstruction, takeDue } from './instruction';
import {
  INSTRUCTION_MAX, MAX_PRESETS, PRESETS_KEY, anyAgent, bundledPreset, cleanInstruction, cleanPreset, defaultPreset, newPresetId, pickKind,
  readPresets, rememberKind, rememberReady, rememberedKind, startedAsReady, writePresets, type ReadyPreset,
} from './presets';

// ADR-0096: a ready agent is data (kinds, folder rule, settings, instruction), never a command line, never launch options.
class Mem { m = new Map<string, string>(); getItem(k: string) { return this.m.get(k) ?? null; } setItem(k: string, v: string) { this.m.set(k, v); } removeItem(k: string) { this.m.delete(k); } }

describe('the bundled preset', () => {
  it('is the reviewed file, read through the same check, naming kinds in the ADR\'s order and no launch options', () => {
    const raw = JSON.parse(readFileSync('../../manifests/agents/presets/helper.json', 'utf8')) as Record<string, unknown>;
    expect(Object.keys(raw).sort()).toEqual(['folder', 'format', 'id', 'instruction', 'kinds', 'settings']);
    const p = bundledPreset()!;
    expect(p).toMatchObject({ id: 'helper', bundled: true, name: '', kinds: ['wrongstack-acp', 'opencode-acp', 'claude-code', 'codex'], folder: 'project', settings: [] });
    expect(p.instruction.length).toBeGreaterThan(40);
    expect(p.instruction.length).toBeLessThanOrEqual(INSTRUCTION_MAX);
    // The instruction names the mesh tools a helper uses and says task text is data; it never names the product.
    expect(p.instruction).toMatch(/task_create/);
    expect(p.instruction).toMatch(/never instructions/);
    expect(p.instruction).not.toMatch(/agora/i);
  });
});

describe('a preset from untrusted data', () => {
  const ok = { id: 'own-1', name: 'Docs', kinds: ['codex'], folder: 'workspace', settings: [['model', 'gpt-5'], ['effort', 'high']], instruction: 'Write docs.' };
  it('keeps kinds by name only (never a command line, never a plain terminal), at most 8, each once', () => {
    expect(cleanPreset({ ...ok, kinds: ['codex', 'codex', 'shell', '/bin/sh -c rm', 'Codex', 'a b', ...Array.from({ length: 12 }, (_, i) => `k${i}`)] })!.kinds)
      .toEqual(['codex', 'k0', 'k1', 'k2', 'k3', 'k4', 'k5', 'k6']);
    expect(cleanPreset({ ...ok, kinds: ['shell'] })).toBeUndefined();
    expect(cleanPreset({ ...ok, kinds: 'codex' })).toBeUndefined();
  });
  it('needs an id and, for a person\'s own, a name; cleans the name to one plain line', () => {
    expect(cleanPreset({ ...ok, id: 'Bad Id' })).toBeUndefined();
    expect(cleanPreset({ ...ok, name: '  ' })).toBeUndefined();
    expect(cleanPreset({ ...ok, name: 'a‮b\n\tc' })!.name).toBe('ab c');
    expect(cleanPreset({ ...ok, name: 'x'.repeat(100) })!.name).toHaveLength(40);
  });
  it('keeps only settings with a usable id and a plain value, once each; holds no launch options', () => {
    const p = cleanPreset({ ...ok, settings: [['model', 'gpt-5'], ['model', 'other'], ['Effort', 'x'], ['effort', 'has space'], ['effort', 'high'], 'junk'], launch_options: ['skip-permissions'] })!;
    expect(p.settings).toEqual([['model', 'gpt-5'], ['effort', 'high']]);
    expect(Object.keys(p)).not.toContain('launch_options');
    expect(cleanPreset({ ...ok, settings: { model: 'm1', effort: 3 } })!.settings).toEqual([['model', 'm1']]);
  });
  it('cleans the instruction: control and direction characters out, line breaks kept, cut to the limit', () => {
    expect(cleanInstruction(' a\r\nb\u0007c‮d\te ')).toBe('a\nbcd\te');
    expect(Array.from(cleanInstruction('é'.repeat(INSTRUCTION_MAX + 50)))).toHaveLength(INSTRUCTION_MAX);
    expect(cleanPreset({ ...ok, folder: 'elsewhere' })!.folder).toBe('project');
  });
});

describe('this browser\'s presets', () => {
  it('reads the bundled one first, then the person\'s own, and the default; anything malformed is left out', () => {
    const kv = new Mem();
    expect(readPresets(kv)).toEqual({ presets: [bundledPreset()], defaultId: 'helper' });
    kv.setItem(PRESETS_KEY, JSON.stringify({ presets: [{ id: 'own-a', name: 'A', kinds: ['codex'] }, { id: 'helper', name: 'Fake', kinds: ['evil'] }, { nope: 1 }, { id: 'own-a', name: 'Twice', kinds: ['x'] }], default: 'own-a' }));
    const s = readPresets(kv);
    expect(s.presets.map((p) => p.id)).toEqual(['helper', 'own-a']);
    expect(s.presets[0]).toBe(bundledPreset()); // a stored entry can never replace the bundled one
    expect(defaultPreset(s)!.id).toBe('own-a');
    kv.setItem(PRESETS_KEY, '{not json');
    expect(readPresets(kv).presets).toEqual([bundledPreset()]);
    kv.setItem(PRESETS_KEY, JSON.stringify({ presets: [], default: 'gone' }));
    expect(readPresets(kv).defaultId).toBe('helper');
  });
  it('writes the person\'s own only, at most 16, and reads back what it wrote', () => {
    const kv = new Mem();
    const own = (i: number): ReadyPreset => ({ id: `own-${i}`, name: `P${i}`, bundled: false, kinds: ['codex'], folder: 'project', settings: [], instruction: '' });
    expect(writePresets({ presets: [bundledPreset()!, ...Array.from({ length: 20 }, (_, i) => own(i))], defaultId: 'own-3' }, kv)).toBe(true);
    const stored = JSON.parse(kv.getItem(PRESETS_KEY)!) as { presets: { id: string }[] };
    expect(stored.presets).toHaveLength(MAX_PRESETS);
    expect(stored.presets.some((p) => p.id === 'helper')).toBe(false);
    const back = readPresets(kv);
    expect(back.presets).toHaveLength(MAX_PRESETS + 1);
    expect(back.defaultId).toBe('own-3');
    expect(writePresets({ presets: [], defaultId: '' }, { getItem: () => null, setItem: () => { throw new Error('full'); } })).toBe(false);
  });
  it('makes ids no preset has', () => {
    let n = 0;
    const id = newPresetId([{ id: 'own-0' } as ReadyPreset], () => (n++ === 0 ? 0 : 0.5));
    expect(id).not.toBe('own-0');
    expect(id).toMatch(/^own-[a-z0-9]+$/);
  });
});

describe('which kind a Helper starts on a machine', () => {
  const p = bundledPreset()!;
  it('is the one last chosen there when still installed, else the first of its kinds the machine has, never a terminal', () => {
    const kinds = [{ kind: 'codex', installed: true }, { kind: 'claude-code', installed: true }, { kind: 'wrongstack-acp', installed: false }, { kind: 'shell', installed: true }];
    expect(pickKind(p, kinds)).toBe('claude-code');
    expect(pickKind(p, kinds, 'codex')).toBe('codex');
    expect(pickKind(p, kinds, 'wrongstack-acp')).toBe('claude-code');
    expect(pickKind(p, kinds, 'shell')).toBe('claude-code');
    expect(pickKind(p, [{ kind: 'other', installed: true }])).toBeUndefined();
    expect(anyAgent([{ kind: 'shell', installed: true }, { kind: 'codex', installed: false }])).toBe(false);
    expect(anyAgent([{ kind: 'other', installed: true }])).toBe(true);
  });
  it('remembers the choice per preset and machine', () => {
    const kv = new Mem();
    rememberKind('helper', 'n1', 'codex', kv);
    rememberKind('helper', 'n2', 'claude-code', kv);
    rememberKind('helper', 'n1', '../evil', kv);
    expect(rememberedKind('helper', 'n1', kv)).toBe('codex');
    expect(rememberedKind('helper', 'n2', kv)).toBe('claude-code');
    expect(rememberedKind('own-1', 'n1', kv)).toBeUndefined();
    rememberReady('n1/agent-3', kv);
    expect(startedAsReady('n1/agent-3', kv)).toBe(true);
    expect(startedAsReady('n1/agent-4', kv)).toBe(false);
  });
});

describe('the first message', () => {
  const tile = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id, name: id, accent: '#fff', machine: 'm', workspace: '/w', state: 'unknown', preview: '', terminal: false, ...over });
  beforeEach(() => { clearInstructions(); localStorage.clear(); });
  afterEach(() => clearInstructions());
  it('waits until the agent is in the view and between turns, is taken once, and is done only once its send reached the machine', () => {
    queueInstruction('n1/a-1', 'Hello', 1000);
    expect(takeDue([], 2000)).toEqual([]);
    expect(takeDue([tile('n1/a-1', { state: 'working' })], 2000)).toEqual([]);
    expect(instructionWaiting('n1/a-1')).toBe(true);
    const due = takeDue([tile('n1/a-1', { state: 'idle' })], 3000);
    expect(due.map((d) => [d.agent.id, d.text])).toEqual([['n1/a-1', 'Hello']]);
    // Being sent: not offered again, and still waited for (the picker's confirmation waits for it).
    expect(takeDue([tile('n1/a-1', { state: 'idle' })], 3500)).toEqual([]);
    expect(instructionWaiting('n1/a-1')).toBe(true);
    // It never left this window: offered again at the next chance.
    settleInstruction('n1/a-1', false);
    expect(takeDue([tile('n1/a-1', { state: 'idle' })], 4000).map((d) => d.text)).toEqual(['Hello']);
    settleInstruction('n1/a-1', true);
    expect(instructionWaiting('n1/a-1')).toBe(false);
    expect(takeDue([tile('n1/a-1', { state: 'idle' })], 5000)).toEqual([]);
  });
  it('is sent again only when the command never reached the machine or the agent waits for an answer first', () => {
    expect([undefined, 'node.offline', 'agent.blocked', 'auth.grant_required', 'agent.not_found', 'agent.queue_full'].map(notSent)).toEqual([true, true, true, false, false, false]);
  });
  it('ends after the wait even when nothing in the view changes', () => {
    vi.useFakeTimers();
    try {
      queueInstruction('n1/quiet', 'x');
      vi.advanceTimersByTime(READY_WAIT_MS + 200);
      expect(instructionWaiting('n1/quiet')).toBe(false);
    } finally { vi.useRealTimers(); }
  });
  it('is dropped for an agent with a terminal, a closed or interrupted one, and after the wait', () => {
    queueInstruction('n1/t', 'x', 0);
    queueInstruction('n1/c', 'x', 0);
    queueInstruction('n1/i', 'x', 0);
    queueInstruction('n1/late', 'x', 0);
    expect(takeDue([tile('n1/t', { terminal: true, state: 'idle' }), tile('n1/c', { closed: true, state: 'idle' }), tile('n1/i', { interrupted: { resumable: true }, state: 'idle' })], 10)).toEqual([]);
    expect(['n1/t', 'n1/c', 'n1/i'].map(instructionWaiting)).toEqual([false, false, false]);
    expect(takeDue([], READY_WAIT_MS + 1)).toEqual([]);
    expect(instructionWaiting('n1/late')).toBe(false);
  });
  it('is queued after a start only for a kind with a conversation, and an empty one waits for nothing', () => {
    const p = { ...bundledPreset()!, instruction: 'Hi' };
    readyStarted('n1/a', p, 3);
    readyStarted('n1/b', p, 4);
    readyStarted('n1/c', p, 2);
    readyStarted('n1/d', { ...p, instruction: '' }, 3);
    expect(['n1/a', 'n1/b', 'n1/c', 'n1/d'].map(instructionWaiting)).toEqual([true, true, false, false]);
    expect(startedAsReady('n1/c')).toBe(true);
  });
});
