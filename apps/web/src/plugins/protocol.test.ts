// The message set (ADR-0114 decision 3 and Verification): the window takes a message only from a frame it made, of a known type and shape,
// within the size limit and the rate; anything else is ignored and counted, and a malformed or oversized message stops the frame. A
// capability not granted answers "not granted".
import { describe, expect, it } from 'vitest';
import { ACTION_BURST, ACTION_RATE, BURST, MAX_AGENT, MAX_CAP, MAX_NOTICE_TEXT, MAX_PANEL, MAX_PREPARED, MAX_STATUS_TEXT, RATE, STOP_AFTER_RATE, actionCapability, actionGranted, badText, checkedPresentation, classify, frameFilter, gate, isPlainObject, messageRouter, parseInbound, rateLimiter } from './protocol';

const read = (id: number, cap = 'agents.read') => ({ agora: 1, type: 'read', id, cap });
const take = (f: ReturnType<typeof frameFilter>, data: unknown) => f.take(() => data);

describe('the message set', () => {
  it('knows exactly boot, read, watch and unwatch of version 1, with nothing extra', () => {
    expect(parseInbound({ agora: 1, type: 'boot' })).toEqual({ type: 'boot' });
    expect(parseInbound(read(3))).toEqual({ type: 'read', id: 3, cap: 'agents.read' });
    expect(parseInbound({ agora: 1, type: 'watch', id: 0, cap: 'theme.read' })).toEqual({ type: 'watch', id: 0, cap: 'theme.read' });
    expect(parseInbound({ agora: 1, type: 'unwatch', id: 9 })).toEqual({ type: 'unwatch', id: 9 });
    for (const bad of [
      null, 'read', [read(1)], { type: 'read', id: 1, cap: 'agents.read' }, { ...read(1), agora: 2 }, { ...read(1), extra: true },
      { ...read(1), id: -1 }, { ...read(1), id: 1.5 }, { ...read(1), id: '1' }, { ...read(1), cap: 7 }, { agora: 1, type: 'sign', id: 1 },
      { agora: 1, type: 'answer', id: 1, approval: 'a' }, { agora: 1, type: 'prompt', text: 'rm -rf /' }, { agora: 1, type: 'boot', x: 1 },
    ]) expect(parseInbound(bad), JSON.stringify(bad)).toBeUndefined();
  });

  // t-2922: the loader's word that the safe-mode key was pressed while the frame had the keyboard; nothing else rides on it.
  it('knows safe-key with no fields, and nothing of that type with any', () => {
    expect(parseInbound({ agora: 1, type: 'safe-key' })).toEqual({ type: 'safe-key' });
    for (const bad of [{ agora: 1, type: 'safe-key', id: 1 }, { agora: 1, type: 'safe-key', href: '/' }, { agora: 2, type: 'safe-key' }]) {
      expect(classify(bad), JSON.stringify(bad)).toBe('type');
    }
  });

  it('reads only plain objects with a bounded number of fields, without serialising or walking anything else', () => {
    for (const v of [new Uint8Array(16), new ArrayBuffer(8), new Map(), new Date(), [1], 'x', 1, null, undefined]) {
      expect(isPlainObject(v), String(v)).toBe(false);
      expect(classify(v)).toBe('type');
    }
    expect(isPlainObject(Object.create(null))).toBe(true);
    // A huge typed array is refused at once: nothing measures it.
    const big = new Uint8Array(16e6);
    const t0 = performance.now();
    for (let i = 0; i < 4; i++) expect(classify(big)).toBe('type');
    expect(performance.now() - t0).toBeLessThan(50);
    // An object with many fields is refused after the sixth, and its toJSON is never called.
    let called = false;
    const many: Record<string, unknown> = { agora: 1, type: 'read', id: 1, cap: 'agents.read', toJSON: () => { called = true; return {}; } };
    for (let i = 0; i < 1000; i++) many[`k${i}`] = i;
    expect(classify(many)).toBe('type');
    expect(called).toBe(false);
    // A capability name over its bound is too long, not a wrong type.
    expect(classify({ ...read(1), cap: 'x'.repeat(MAX_CAP + 1) })).toBe('size');
    expect(classify({ ...read(1), cap: 'x'.repeat(MAX_CAP) })).toEqual({ type: 'read', id: 1, cap: 'x'.repeat(MAX_CAP) });
  });
});

describe('host-drawn plugin output', () => {
  it('bounds text and options and accepts no agent, URL or style fields', () => {
    const status = { agora: 1, type: 'status', id: 2, text: 'Ready', icon: 'check', tone: 'done' };
    const notice = { agora: 1, type: 'notice', id: 3, text: 'Finished', icon: 'clock' };
    expect(classify(status)).toEqual({ type: 'status', id: 2, text: 'Ready', icon: 'check', tone: 'done' });
    expect(classify(notice)).toEqual({ type: 'notice', id: 3, text: 'Finished', icon: 'clock' });
    expect(classify({ ...status, text: null })).toMatchObject({ type: 'status', text: null });
    expect(classify({ ...notice, text: null })).toBe('type');
    expect(classify({ ...status, text: 'x'.repeat(MAX_STATUS_TEXT + 1) })).toBe('size');
    expect(classify({ ...notice, text: 'x'.repeat(MAX_NOTICE_TEXT + 1) })).toBe('size');
    expect(classify({ ...notice, icon: 'x'.repeat(33) })).toBe('size');
    for (const extra of [{ agent: 'a1' }, { style: 'color: red' }, { url: 'https://example.test' }, { tone: 'working' }]) {
      expect(classify({ ...notice, ...extra })).toBe('type');
    }
  });

  it('uses the fixed icon and tone lists and refuses hidden or multiline text', () => {
    expect(checkedPresentation({ type: 'status', id: 1, text: 'Build ready' })).toEqual({ type: 'status', segment: { text: 'Build ready', tone: 'neutral' } });
    expect(checkedPresentation({ type: 'notice', id: 1, text: 'Built', icon: 'check' })).toEqual({ type: 'notice', notice: { text: 'Built', icon: 'check' } });
    for (const text of ['a\nb', 'a\tb', 'a\u202eb', 'a\u200bb', '\ud800', ' ']) {
      expect(checkedPresentation({ type: 'notice', id: 1, text })).toBe('bad-text');
    }
    for (const icon of ['warn', 'bell', 'bolt', 'key', 'custom']) {
      expect(checkedPresentation({ type: 'notice', id: 1, text: 'Built', icon })).toBe('bad-icon');
    }
    expect(checkedPresentation({ type: 'status', id: 1, text: 'Build ready', tone: 'danger' })).toBe('bad-text');
  });
});

describe('a frame\'s filter', () => {
  it('ignores and counts an unknown type, an oversized message and a typed array, each the first and last read of its frame', () => {
    const cases: [unknown, 'type' | 'size'][] = [[{ agora: 1, type: 'open-window', url: 'https://example.com' }, 'type'], [{ ...read(1), cap: 'x'.repeat(10_000) }, 'size'], [new Uint8Array(1_000_000), 'type']];
    for (const [bad, why] of cases) {
      const f = frameFilter(() => 0);
      expect(take(f, read(2))).toEqual({ type: 'read', id: 2, cap: 'agents.read' });
      expect(take(f, bad)).toBeUndefined();
      expect(f.counts[why]).toBe(1);
      expect(take(f, read(3))).toBeUndefined();
    }
  });

  it('spends the rate before reading, so well-formed messages over it are cut at the burst', () => {
    let now = 0;
    const f = frameFilter(() => now);
    let taken = 0;
    for (let i = 0; i < BURST + 10; i++) if (take(f, read(i))) taken++;
    expect([taken, f.counts.rate]).toEqual([BURST, 10]);
    now += 1000;
    taken = 0;
    for (let i = 0; i < RATE * 3; i++) if (take(f, read(i))) taken++;
    expect(taken).toBe(RATE);
  });

  it('stops a frame at its first malformed or oversized message, whatever it is', () => {
    for (const bad of [new Uint8Array(8), { agora: 1, type: 'nope' }, { ...read(1), cap: 'x'.repeat(MAX_CAP + 1) }, 'x', null]) {
      let floods = 0;
      const f = frameFilter(() => 0, () => { floods++; });
      expect(take(f, read(1))).toBeDefined();
      expect([floods, f.flooding]).toEqual([0, false]);
      take(f, bad);
      expect([floods, f.flooding], JSON.stringify(bad)).toEqual([1, true]);
      // Nothing more is read from a stopped frame.
      let reads = 0;
      f.take(() => { reads++; return read(2); });
      expect([floods, reads]).toEqual([1, 0]);
    }
  });

  it('says why it stopped a frame: unreadable (malformed or oversized) or over the rate', () => {
    const why: string[] = [];
    const bad = frameFilter(() => 0, (reason) => { why.push(String(reason)); });
    take(bad, { agora: 1, type: 'nope' });
    const big = frameFilter(() => 0, (reason) => { why.push(String(reason)); });
    take(big, { ...read(1), cap: 'x'.repeat(MAX_CAP + 1) });
    const rate = frameFilter(() => 0, (reason) => { why.push(String(reason)); });
    for (let i = 0; i < BURST + STOP_AFTER_RATE; i++) take(rate, read(i));
    expect(why).toEqual(['unreadable', 'unreadable', 'rate']);
  });

  it('keeps the rate for well-formed messages, and stops a frame only after STOP_AFTER_RATE over it', () => {
    let floods = 0;
    const f = frameFilter(() => 0, () => { floods++; });
    for (let i = 0; i < BURST + STOP_AFTER_RATE - 1; i++) take(f, read(i));
    expect([floods, f.flooding, f.counts.rate]).toEqual([0, false, STOP_AFTER_RATE - 1]);
    take(f, read(0));
    expect([floods, f.flooding]).toEqual([1, true]);
  });

  it('reads a message\'s data only once the rate allows it', () => {
    const f = frameFilter(() => 0);
    let reads = 0;
    for (let i = 0; i < BURST + 25; i++) f.take(() => { reads++; return read(i); });
    expect(reads).toBe(BURST);
    expect(f.counts.rate).toBe(25);
  });

  it('refills the bucket over time, never past the burst', () => {
    const allow = rateLimiter(10, 5);
    for (let i = 0; i < 5; i++) expect(allow(0)).toBe(true);
    expect(allow(0)).toBe(false);
    expect(allow(100)).toBe(true);
    expect(allow(100)).toBe(false);
    let n = 0;
    for (let i = 0; i < 20; i++) if (allow(100_000)) n++;
    expect(n).toBe(5);
  });
});

describe('the router', () => {
  it('takes a message only from a frame it knows, by its window, and counts the rest as strays', () => {
    const r = messageRouter();
    const frameA = {};
    const frameB = {};
    const got: unknown[] = [];
    const off = r.add(frameA, frameFilter(() => 0), (m) => got.push(['a', m]));
    r.add(frameB, frameFilter(() => 0), (m) => got.push(['b', m]));
    expect(r.receive({ source: frameA, data: read(1) })).toBe(true);
    expect(r.receive({ source: frameB, data: read(2) })).toBe(true);
    // The window itself, another page, an extension, an unknown frame, no source at all.
    for (const source of [{}, null, undefined, globalThis]) expect(r.receive({ source, data: read(3) })).toBe(false);
    expect(r.strays.count).toBe(4);
    expect(got).toEqual([['a', { type: 'read', id: 1, cap: 'agents.read' }], ['b', { type: 'read', id: 2, cap: 'agents.read' }]]);
    off();
    expect(r.receive({ source: frameA, data: read(4) })).toBe(false);
    expect(r.size).toBe(1);
  });
});

describe('the gate', () => {
  it('answers "not granted" for a capability the person did not allow and "unknown capability" for a name that is none', () => {
    expect(gate('agents.read', ['agents.read'])).toEqual({ ok: true, cap: 'agents.read' });
    expect(gate('usage.read', ['agents.read'])).toEqual({ ok: false, error: 'not-granted' });
    expect(gate('chat.read', [])).toEqual({ ok: false, error: 'not-granted' });
    for (const cap of ['terminal.read', 'approvals.read', 'actions.sign', '__proto__', '']) expect(gate(cap, ['agents.read'])).toEqual({ ok: false, error: 'unknown-capability' });
  });
  it('an action\'s capability has nothing to read: a read or watch of it is "unknown capability", even when granted', () => {
    for (const cap of ['pane.open', 'agent.focus']) expect(gate(cap, ['pane.open', 'agent.focus'])).toEqual({ ok: false, error: 'unknown-capability' });
  });
});

describe('actions (ADR-0114 Amendment B, B2)', () => {
  const open = (over: Record<string, unknown> = {}) => ({ agora: 1, type: 'open', id: 4, panel: 'view', agent: null, ...over });
  const focus = (over: Record<string, unknown> = {}) => ({ agora: 1, type: 'focus', id: 5, agent: 'a1', ...over });
  it('knows open and focus with exactly their fields', () => {
    expect(parseInbound(open())).toEqual({ type: 'open', id: 4, panel: 'view', agent: null });
    expect(parseInbound(open({ agent: 'a1' }))).toEqual({ type: 'open', id: 4, panel: 'view', agent: 'a1' });
    expect(parseInbound(focus())).toEqual({ type: 'focus', id: 5, agent: 'a1' });
    for (const bad of [
      open({ agent: undefined }), open({ agent: 3 }), open({ panel: null }), open({ id: -1 }), open({ extra: 1 }), focus({ agent: null }),
      focus({ panel: 'view' }), { agora: 1, type: 'open', id: 4, panel: 'view' }, { agora: 1, type: 'focus', id: 5 },
      { agora: 1, type: 'command', command: 'x' },
    ]) expect(classify(bad), JSON.stringify(bad)).toBe('type');
  });
  it('a panel or agent id over its bound is too long (which stops the frame), at the bound it is read', () => {
    expect(classify(open({ panel: 'p'.repeat(MAX_PANEL + 1) }))).toBe('size');
    expect(classify(open({ agent: 'a'.repeat(MAX_AGENT + 1) }))).toBe('size');
    expect(classify(focus({ agent: 'a'.repeat(MAX_AGENT + 1) }))).toBe('size');
    expect(classify(open({ panel: 'p'.repeat(MAX_PANEL), agent: 'a'.repeat(MAX_AGENT) }))).toMatchObject({ type: 'open' });
  });
  it('each action needs its own capability, granted', () => {
    expect(actionCapability({ type: 'open', id: 1, panel: 'v', agent: null })).toBe('pane.open');
    expect(actionCapability({ type: 'focus', id: 1, agent: 'a' })).toBe('agent.focus');
    expect(actionGranted('pane.open', ['agents.read', 'pane.open'])).toBe(true);
    expect(actionGranted('agent.focus', ['agents.read', 'pane.open'])).toBe(false);
  });
  it('knows prepare with exactly its fields and bounds, and needs prompt.prepare', () => {
    const prepare = (over: Record<string, unknown> = {}) => ({ agora: 1, type: 'prepare', id: 7, agent: 'a1', text: 'Please run the tests', ...over });
    expect(parseInbound(prepare())).toEqual({ type: 'prepare', id: 7, agent: 'a1', text: 'Please run the tests' });
    for (const bad of [prepare({ text: null }), prepare({ agent: null }), prepare({ extra: 1 }), { agora: 1, type: 'prepare', id: 7, agent: 'a1' }]) expect(classify(bad), JSON.stringify(bad)).toBe('type');
    expect(classify(prepare({ text: 'x'.repeat(MAX_PREPARED + 1) }))).toBe('size');
    expect(classify(prepare({ text: 'x'.repeat(MAX_PREPARED) }))).toMatchObject({ type: 'prepare' });
    expect(actionCapability({ type: 'prepare', id: 1, agent: 'a', text: 't' })).toBe('prompt.prepare');
  });
  it('refuses text the window will not put in a box: empty, control, invisible or bidi characters, half a pair, a leading command sign', () => {
    for (const ok of ['Run the tests', 'line one\nline two', 'a\tb', 'path a/b', 'ğüşıöç 😀', '  leading space']) expect(badText(ok), JSON.stringify(ok)).toBe(false);
    for (const bad of ['', '   ', 'a\rb', 'a\u0007b', 'a\u200bb', 'a\u202eb', 'a\u2066b', 'a\ufeffb', 'a\ud800b', '/exit', '  /model x', 'a\u0085b', '!rm -rf build', ' # remember this']) expect(badText(bad), JSON.stringify(bad)).toBe(true);
    expect(badText('Fix issue #12 and print "hi!"')).toBe(false);
  });
  it('allows one action a second with a burst of two', () => {
    const allow = rateLimiter(ACTION_RATE, ACTION_BURST);
    expect([allow(0), allow(10), allow(20)]).toEqual([true, true, false]);
    expect(allow(1020)).toBe(true);
    expect(allow(1030)).toBe(false);
  });
});
