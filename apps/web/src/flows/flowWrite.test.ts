import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { Flow } from './flow';
import { goldenOf, readFlow } from './flowRead';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import { tomlString, writeFlow } from './flowWrite';

const enc = new TextEncoder();
const DIR = '../../schema/fixtures/flows';

const flowOf = (bytes: Uint8Array): Flow => {
  const r = readFlow(bytes);
  if (!r.ok) throw new Error(`refused: ${JSON.stringify(r.error)}`);
  return r.flow;
};
const again = (text: string): Flow => flowOf(enc.encode(text));

// t-6175: the visual editor writes the flow back as TOML; the node signs and reads exactly those bytes.
describe('writeFlow', () => {
  it('keeps the original signature for one task, and round trips several', () => {
    const original = writeFlow(again(LEAD_DEV_REVIEW_TOML));
    expect(writeFlow(again('at_once = 1\n' + original))).toBe(original);
    for (const atOnce of [2, 5, 16]) {
      const flow = again('at_once = ' + atOnce + '\n' + original);
      expect(flow.atOnce).toBe(atOnce);
      expect(again(writeFlow(flow))).toEqual(flow);
    }
    for (const value of ['0', '17', '"3"', '3.0']) {
      expect(readFlow(enc.encode('at_once = ' + value + '\n' + original))).toEqual({ ok: false, error: { code: 'invalid', at: '', key: 'at_once' } });
    }
  });

  it('writes every fixture flow so it reads back as the same flow, in one stable form', () => {
    const flows = readdirSync(DIR).filter((f) => f.endsWith('.toml') && !f.startsWith('err-')).sort();
    expect(flows.length).toBeGreaterThanOrEqual(3);
    for (const f of flows) {
      const read = readFlow(new Uint8Array(readFileSync(`${DIR}/${f}`)));
      expect(read.ok, f).toBe(true);
      if (!read.ok) continue;
      const written = writeFlow(read.flow);
      expect(goldenOf(readFlow(enc.encode(written))), f).toEqual(goldenOf(read));
      expect(writeFlow(again(written)), f).toBe(written);
    }
  });

  // Each `ok-NAME.toml` has `ok-written-NAME.toml` beside it: exactly what this writer makes of it. agora-core's fixture test reads that
  // file with the node's own parser and writes its golden reading (`ok-written-NAME.json`), which must be the original's: the node takes
  // what the window writes, as the same flow. A missing one is written when AGORA_WRITE_FIXTURES is set; an existing one is never rewritten.
  it('writes what agora-core reads as the same flow (the ok-written-* fixtures)', () => {
    const originals = readdirSync(DIR).filter((f) => f.startsWith('ok-') && !f.startsWith('ok-written-') && f.endsWith('.toml')).sort();
    expect(originals.length).toBeGreaterThanOrEqual(3);
    const pairs = originals.map((f) => [f, `${DIR}/ok-written-${f.slice('ok-'.length)}`, writeFlow(flowOf(new Uint8Array(readFileSync(`${DIR}/${f}`))))] as const);
    for (const [, path, written] of pairs) if (!existsSync(path) && process.env.AGORA_WRITE_FIXTURES) writeFileSync(path, written);
    for (const [f, path, written] of pairs) {
      expect(readFileSync(path, 'utf8'), path).toBe(written);
      const golden = path.replace(/\.toml$/, '.json');
      expect(JSON.parse(readFileSync(golden, 'utf8')), golden).toEqual(JSON.parse(readFileSync(`${DIR}/${f.replace(/\.toml$/, '.json')}`, 'utf8')));
    }
  });

  it('leaves out the defaults and writes a plain edge as its target', () => {
    const text = writeFlow(again(LEAD_DEV_REVIEW_TOML));
    expect(text.startsWith('format = 1\nname = ')).toBe(true);
    expect(text).not.toContain('column = "todo"');
    expect(text).not.toContain('timeout_s = 600');
    expect(text).not.toContain('dir = "."');
    expect(text).toMatch(/\nnext = "[a-z0-9._-]+"\n/);
    // A loop keeps its cap only when the flow gave one.
    expect(text).toContain('max = 3');
  });

  it('writes every kind and every optional key', () => {
    const text = `format = 1
name = "all"
slots = ["dev", "rev"]

[[steps]]
id = "take"
kind = "take"
column = "blocked"
label = "Ready"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "dev"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
seconds = 90
next = "check"
given_back = { to = "give", note = "Again", max = 2, exhausted = { to = "tell", note = "Stop" } }
timeout = "tell"

[[steps]]
id = "check"
kind = "check"
argv = ["cargo", "test", "a b"]
dir = "crates/x"
timeout_s = 120
env = { RUST_LOG = "debug", A_B = "1" }
metric = { after = "coverage:", at_least = 72.5 }
next = "ok"

[[steps]]
id = "ok"
kind = "branch"
if_true = "move"
if_false = { to = "give", note = "Fix it", tail = true, max = 10 }

[[steps]]
id = "move"
kind = "move"
column = "doing"
next = "tell"

[[steps]]
id = "tell"
kind = "message"
to = "rev"
text = "Done: \\"quoted\\" \\\\ and a\\nnew line\\ttab"
next = "lead"

[[steps]]
id = "lead"
kind = "message"
to = "leader"
text = "x"
next = "ask"

[[steps]]
id = "ask"
kind = "ask"
for = "go_on"
text = "Go on?"
next = "review"
returned = "take"

[[steps]]
id = "review"
kind = "ask"
for = "review"
next = "take"
`;
    const flow = again(text);
    const written = writeFlow(flow);
    expect(again(written)).toEqual(flow);
    expect(written).toContain('env = { A_B = "1", RUST_LOG = "debug" }');
    expect(written).toContain('metric = { after = "coverage:", at_least = 72.5 }');
    expect(written).toContain('given_back = { to = "give", note = "Again", max = 2, exhausted = { to = "tell", note = "Stop" } }');
    expect(written).toContain('if_false = { to = "give", note = "Fix it", tail = true, max = 10 }');
  });

  it('escapes what TOML does not take as it is, and writes metric bounds that read back the same', () => {
    expect(tomlString('a"b\\c\n\r\t\u0001\u007f\u0080é')).toBe('"a\\"b\\\\c\\n\\r\\t\\u0001\\u007F\u0080é"');
    expect(tomlString('x\ud800y')).toBe('"x�y"');
    const base = again('format = 1\nname = "m"\n\n[[steps]]\nid = "c"\nkind = "check"\nargv = ["x"]\nmetric = { after = "a", at_most = 1 }\nnext = "b"\n\n[[steps]]\nid = "b"\nkind = "branch"\nif_true = "c"\nif_false = "c"\n');
    for (const n of [0, -3, 0.5, 1e21, 1e20, -2.5e-7, 2 ** 53, -0]) {
      const flow: Flow = { ...base, steps: base.steps.map((s) => (s.kind === 'check' ? { ...s, metric: { after: 'a', atMost: n } } : s)) };
      const read = again(writeFlow(flow));
      const check = read.steps[0];
      expect(check?.kind === 'check' && check.metric?.atMost, String(n)).toBe(n);
    }
  });
});
