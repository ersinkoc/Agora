// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentTileModel } from '../model';
import { hasHidden } from '../net/hidden';
import { clearInstructions, firstMessageFor, firstMessageLeft, instructionWaiting, leftTyped, NOT_READY_AGAIN_MS, notSent, PROMPT_STARTUP, queueInstruction, readyStarted, READY_WAIT_MS, settleInstruction, takeDue } from './instruction';
import {
  INSTRUCTION_MAX, MAX_PRESETS, PRESETS_KEY, anyAgent, bundledPreset, cleanInstruction, cleanName, cleanPreset, defaultPreset, newPresetId, pickKind,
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
  it('does not let hidden-character removal join lone surrogates into a hidden tag character', () => {
    const astralTag = '\udb41\udc41'; // U+E0041, a hidden tag character
    const splitTag = '\udb41\u200b\udc41'; // its two lone surrogates, separated by a zero-width space
    expect(hasHidden(astralTag)).toBe(true);
    expect(hasHidden(splitTag)).toBe(true);
    expect(cleanName(splitTag)).not.toBe(astralTag);
    expect(hasHidden(cleanName(splitTag))).toBe(false);
    expect(cleanInstruction(splitTag)).not.toBe(astralTag);
    expect(hasHidden(cleanInstruction(splitTag))).toBe(false);
  });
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
  // ADR-0057: the window's one list of hidden characters (`net/hidden.ts`, mirrored from
  // `crates/agora-core/src/hidden-characters.txt`) is wider than control and direction characters: a paste carries soft hyphens,
  // zero-width spaces, word joiners, variation selectors and tag characters. A name that keeps one reads as another preset's in the
  // picker, and an instruction is typed into the agent's terminal with the character unseen.
  it('strips every hidden character the window\'s one list names from a preset\'s name and instruction', () => {
    for (const hidden of ['\u00ad', '\u200b', '\u2060', '\ufe0f', '\u{e0041}']) {
      expect(hasHidden(`Review${hidden}`)).toBe(true);
      expect(cleanName(`Review${hidden}`)).toBe('Review');
      expect(cleanName(`  Review${hidden}  `)).toBe('Review');
      expect(hasHidden(cleanInstruction(`run${hidden} the tests`))).toBe(false);
      // The older list's control and direction characters still go, a carriage return still folds to a line break, a tab stays.
      expect(cleanInstruction(`a\u202e${hidden}b\rc\td`)).toBe('ab\nc\td');
    }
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
    // F518530: its answer was lost on the way, so it goes again under the same key and the machine does it once.
    settleInstruction('n1/a-1', false, 3600, false, true);
    const again = takeDue([tile('n1/a-1', { state: 'idle' })], 3700);
    expect(again.map((d) => [d.text, d.key])).toEqual([['Hello', due[0]?.key]]);
    expect(due[0]?.key).toBeTruthy();
    // It never left this window, or the machine answered (the agent asks something first): offered again at the next chance, under a new
    // key, as the machine would answer the old one with its refusal for ever.
    settleInstruction('n1/a-1', false, 3800);
    const third = takeDue([tile('n1/a-1', { state: 'idle' })], 4000);
    expect(third.map((d) => d.text)).toEqual(['Hello']);
    expect(third[0]?.key).not.toBe(due[0]?.key);
    settleInstruction('n1/a-1', true);
    expect(instructionWaiting('n1/a-1')).toBe(false);
    expect(takeDue([tile('n1/a-1', { state: 'idle' })], 5000)).toEqual([]);
  });
  it('is sent again only when the command never reached the machine or the agent waits for an answer first', () => {
    expect([undefined, 'node.offline', 'agent.blocked', 'auth.grant_required', 'agent.not_found', 'agent.queue_full'].map((c) => notSent(c))).toEqual([true, true, true, false, false, false]);
    // ADR-0145: a terminal agent's screen was not ready yet: again later. Typed but not entered: left for the person, never again.
    expect(notSent('agent.blocked', { reason: 'not_ready' })).toBe(true);
    expect(notSent('agent.blocked', { reason: 'typed' })).toBe(false);
  });
  it('ends after the wait even when nothing in the view changes', () => {
    vi.useFakeTimers();
    try {
      queueInstruction('n1/quiet', 'x');
      vi.advanceTimersByTime(READY_WAIT_MS + 200);
      expect(instructionWaiting('n1/quiet')).toBe(false);
    } finally { vi.useRealTimers(); }
  });
  it('a re-queued first message keeps its own wait', () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(0);
      queueInstruction('n1/requeued', 'first', 0);
      vi.advanceTimersByTime(50);
      queueInstruction('n1/requeued', 'second', 50);
      // The first wait's timer fires here; the replacement is not due until its own 100 ms grace has passed.
      vi.advanceTimersByTime(READY_WAIT_MS + 50);
      expect(instructionWaiting('n1/requeued')).toBe(true);
      vi.advanceTimersByTime(100);
      expect(instructionWaiting('n1/requeued')).toBe(false);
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
    readyStarted('n1/a', p, firstMessageFor('wrongstack-acp', 3, []));
    readyStarted('n1/b', p, firstMessageFor('x', 4, undefined));
    readyStarted('n1/c', p, firstMessageFor('claude-code', 2, []));
    readyStarted('n1/d', { ...p, instruction: '' }, firstMessageFor('x', 3, []));
    expect(['n1/a', 'n1/b', 'n1/c', 'n1/d'].map(instructionWaiting)).toEqual([true, true, false, false]);
    expect(startedAsReady('n1/c')).toBe(true);
  });
  // ADR-0145 point 2.
  it('goes to a terminal agent only of a kind with ready-screen rules, on a machine that waits for its ready screen', () => {
    expect(firstMessageFor('claude-code', 2, [PROMPT_STARTUP])).toBe('terminal');
    expect(firstMessageFor('codex', 1, ['task.dispatch', PROMPT_STARTUP])).toBe('terminal');
    expect(firstMessageFor('wrongstack', 2, [PROMPT_STARTUP])).toBe('terminal');
    // An older machine types at once; a kind without the rules has nothing to wait for.
    expect(firstMessageFor('claude-code', 2, ['task.dispatch'])).toBeUndefined();
    expect(firstMessageFor('claude-code', 2, undefined)).toBeUndefined();
    expect(firstMessageFor('shell', 1, [PROMPT_STARTUP])).toBeUndefined();
    expect(firstMessageFor('aider', 2, [PROMPT_STARTUP])).toBeUndefined();
    // A conversation is still a conversation.
    expect(firstMessageFor('claude-code', 4, [])).toBe('chat');
  });
  it('waits until a terminal agent has its terminal, is sent between turns, and again only a little after a not-ready answer', () => {
    const p = { ...bundledPreset()!, instruction: 'Hi' };
    readyStarted('n1/t', p, 'terminal', 0);
    // Not known to have a terminal yet, or working: nothing.
    expect(takeDue([tile('n1/t', { terminal: undefined, state: 'idle' })], 10)).toEqual([]);
    expect(takeDue([tile('n1/t', { terminal: true, state: 'working' })], 20)).toEqual([]);
    expect(takeDue([tile('n1/t', { terminal: true, state: 'idle' })], 30).map((d) => d.text)).toEqual(['Hi']);
    // not_ready: again, but not before NOT_READY_AGAIN_MS.
    settleInstruction('n1/t', false, 1000);
    expect(takeDue([tile('n1/t', { terminal: true, state: 'idle' })], 1000 + NOT_READY_AGAIN_MS - 1)).toEqual([]);
    expect(takeDue([tile('n1/t', { terminal: true, state: 'idle' })], 1000 + NOT_READY_AGAIN_MS).map((d) => d.text)).toEqual(['Hi']);
    settleInstruction('n1/t', true);
    expect(instructionWaiting('n1/t')).toBe(false);
    expect(firstMessageLeft('n1/t')).toBe(false);
    // Typed but not entered: done, never sent again, and the pane says where it is.
    readyStarted('n1/v', p, 'terminal', 0);
    expect(takeDue([tile('n1/v', { terminal: true, state: 'idle' })], 10)).toHaveLength(1);
    expect(leftTyped('agent.blocked', { reason: 'typed' })).toBe(true);
    expect(leftTyped('agent.blocked', { reason: 'not_ready' })).toBe(false);
    settleInstruction('n1/v', !notSent('agent.blocked', { reason: 'typed' }), 20, true);
    expect(instructionWaiting('n1/v')).toBe(false);
    expect(firstMessageLeft('n1/v')).toBe(true);
    expect(takeDue([tile('n1/v', { terminal: true, state: 'idle' })], 10_000)).toEqual([]);
    // One queued for a terminal that turns out to be a chat agent is dropped, as the other way round.
    readyStarted('n1/u', p, 'terminal', 0);
    expect(takeDue([tile('n1/u', { terminal: false, state: 'idle' })], 10)).toEqual([]);
    expect(instructionWaiting('n1/u')).toBe(false);
    // A chat agent's own retry is not held back.
    readyStarted('n1/c', p, 'chat', 0);
    expect(takeDue([tile('n1/c', { state: 'idle' })], 10)).toHaveLength(1);
    settleInstruction('n1/c', false, 20);
    expect(takeDue([tile('n1/c', { state: 'idle' })], 21)).toHaveLength(1);
  });
});
