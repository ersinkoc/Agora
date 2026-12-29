import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { goldenOf, readFlow, type FlowError } from './flowRead';
import { LEAD_DEV_REVIEW } from './flowDemo';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const enc = new TextEncoder();
const read = (text: string) => readFlow(enc.encode(text));
const refusal = (text: string): FlowError | undefined => { const r = read(text); return r.ok ? undefined : r.error; };
const HEAD = 'format = 1\nname = "f"\nslots = ["dev"]\n';
const take = '[[steps]]\nid = "take"\nkind = "take"\nnext = "give"\n';
const give = '[[steps]]\nid = "give"\nkind = "give"\nslot = "dev"\nnext = "take"\n';

describe('reading a flow in the window (t-6005)', () => {
  it('reads the shipped template into the steps the window draws', () => {
    const r = read(LEAD_DEV_REVIEW_TOML);
    // t-17355 (ADR-0125 Amendment E): the shipped file also sends returned work back to the developer; the demo's flow does not.
    const returned = { to: 1, note: 'The person returned this work. Read the task again: it may have been changed. Say in your report what is different now.', max: 2 };
    const steps = LEAD_DEV_REVIEW.steps.map((s) => (s.kind === 'ask' ? { ...s, returned } : s));
    expect(r).toEqual({ ok: true, flow: { ...LEAD_DEV_REVIEW, steps } });
  });

  it('is the same text as docs/specs/flows.md’s template', () => {
    const doc = readFileSync('../../docs/specs/flows.md', 'utf8');
    const block = /`lead-dev-review`:\n\n```toml\n([\s\S]*?)```/.exec(doc)?.[1];
    // The spec's block is the signed fixture's bytes; the window's copy adds the `label = "flow"` line to the take step (t-6990) and
    // the `returned` way to its Review step (t-17355), and is otherwise the same text.
    const labelled = 'column = "todo"\nlabel = "flow"\nnext = "give-developer"\n';
    const returned = 'returned = { to = "give-developer", max = 2, note = "The person returned this work. Read the task again: it may have been changed. Say in your report what is different now." }\n';
    expect(LEAD_DEV_REVIEW_TOML.split(labelled)).toHaveLength(2);
    expect(LEAD_DEV_REVIEW_TOML.split(returned)).toHaveLength(2);
    expect(block).toBe(LEAD_DEV_REVIEW_TOML.replace(labelled, 'column = "todo"\nnext = "give-developer"\n').replace(returned, ''));
  });

  it('refuses with the Rust reading’s codes, in its order', () => {
    expect(refusal('not toml = [')).toEqual({ code: 'not_toml', at: '', key: '' });
    expect(readFlow(new Uint8Array([0xff]))).toEqual({ ok: false, error: { code: 'not_text', at: '', key: '' } });
    expect(refusal('zeta = 1\nalpha = 2\n')).toEqual({ code: 'unknown_key', at: '', key: 'alpha' });
    expect(refusal('format = 1.0\n')).toEqual({ code: 'format', at: '', key: 'format' });
    expect(refusal('format = 1\n')).toEqual({ code: 'missing', at: '', key: 'name' });
    expect(refusal('format = 1\nname = "F"\n')).toEqual({ code: 'invalid', at: '', key: 'name' });
    expect(refusal(HEAD.replace('["dev"]', '["dev", "dev"]') + take + give)).toEqual({ code: 'invalid', at: '', key: 'slots' });
    expect(refusal(HEAD + take + take)).toEqual({ code: 'duplicate_id', at: 'take', key: 'id' });
    expect(refusal(HEAD + take + give.replace('"dev"', '"qa"'))).toEqual({ code: 'unknown_slot', at: 'give', key: 'slot' });
    expect(refusal(HEAD + take + give.replace('next = "take"', 'next = "nope"'))).toEqual({ code: 'unknown_step', at: 'give', key: 'next' });
    expect(refusal(HEAD + take + give + '[[steps]]\nid = "x"\nkind = "move"\ncolumn = "doing"\nnext = "take"\n')).toEqual({ code: 'unreachable', at: 'x', key: '' });
    expect(refusal(HEAD + take + give.replace('next = "take"', 'next = { to = "take", max = 2 }'))).toEqual({ code: 'edge', at: 'give', key: 'next' });
    expect(refusal(HEAD + take + give.replace('next = "take"', 'next = { to = "take", bad = 1 }'))).toEqual({ code: 'unknown_key', at: 'give', key: 'next.bad' });
    expect(refusal(HEAD + take.replace('next = "give"', 'next = "c"') + '[[steps]]\nid = "c"\nkind = "check"\nargv = []\nnext = "take"\n')).toEqual({ code: 'invalid', at: 'c', key: 'argv' });
    expect(refusal(HEAD + take.replace('next = "give"', 'next = "c"') + '[[steps]]\nid = "c"\nkind = "check"\nargv = ["x"]\nnext = "take"\n')).toEqual({ code: 'branch', at: 'c', key: 'next' });
    expect(refusal(HEAD + take.replace('next = "give"', 'next = "c"') + '[[steps]]\nid = "c"\nkind = "check"\nargv = ["x"]\ndir = "../up"\nnext = "take"\n')).toEqual({ code: 'invalid', at: 'c', key: 'dir' });
    expect(refusal(HEAD + take.replace('next = "give"', 'next = "c"') + '[[steps]]\nid = "c"\nkind = "check"\nargv = ["x"]\nenv = { PATH = "/x" }\nnext = "take"\n')).toEqual({ code: 'invalid', at: 'c', key: 'env' });
    expect(refusal(HEAD + take.replace('next = "give"', 'next = "c"') + '[[steps]]\nid = "c"\nkind = "check"\nargv = ["x"]\nmetric = { after = "a", at_least = 1, at_most = 2 }\nnext = "take"\n')).toEqual({ code: 'invalid', at: 'c', key: 'metric' });
    expect(refusal(HEAD + '[[steps]]\nid = "w"\nkind = "wait"\nfor = "reported"\nseconds = 5\nnext = "w"\n')).toEqual({ code: 'missing', at: 'w', key: 'timeout' });
    expect(refusal(HEAD + '[[steps]]\nid = "a"\nkind = "ask"\nfor = "review"\ntext = "x"\nnext = "a"\n')).toEqual({ code: 'invalid', at: 'a', key: 'text' });
    expect(refusal(HEAD + '[[steps]]\nid = "t"\nkind = "take"\nlabel = "a\\u0007"\nnext = "t"\n')).toEqual({ code: 'invalid', at: 't', key: 'label' });
    expect(readFlow(new Uint8Array(64 * 1024 + 1))).toEqual({ ok: false, error: { code: 'too_large', at: '', key: '' } });
  });

  it('refuses TOML integers outside signed 64-bit as not_toml, as the node does', () => {
    const flow = (bound: string) => HEAD + '[[steps]]\nid = "take"\nkind = "take"\nnext = "check"\n'
      + '[[steps]]\nid = "check"\nkind = "check"\nargv = ["true"]\n'
      + `metric = { after = "lines:", at_least = ${bound} }\nnext = "branch"\n`
      + '[[steps]]\nid = "branch"\nkind = "branch"\nif_true = "end"\nif_false = "end"\n'
      + '[[steps]]\nid = "end"\nkind = "message"\nto = "leader"\ntext = "done"\nnext = "take"\n';
    for (const ok of ['80', '9223372036854775807', '-9223372036854775808']) {
      expect(read(flow(ok)).ok, ok).toBe(true);
    }
    for (const bad of ['9223372036854775808', '-9223372036854775809']) {
      expect(refusal(flow(bad)), bad).toEqual({ code: 'not_toml', at: '', key: '' });
    }
    // Rust's toml refuses the integer wherever it appears, before any unknown-key check.
    expect(refusal('x = 9223372036854775808\n')).toEqual({ code: 'not_toml', at: '', key: '' });
  });

  it('reads every fixture flow as the node does (schema/fixtures/flows, written by agora-core’s tests)', () => {
    const dir = '../../schema/fixtures/flows';
    const flows = readdirSync(dir).filter((f) => f.endsWith('.toml')).sort();
    expect(flows.length).toBeGreaterThanOrEqual(40);
    for (const f of flows) {
      const want = JSON.parse(readFileSync(`${dir}/${f.replace(/\.toml$/, '.json')}`, 'utf8'));
      expect(goldenOf(readFlow(new Uint8Array(readFileSync(`${dir}/${f}`)))), f).toEqual(want);
    }
  });

  it('writes a reading as the golden outputs do', () => {
    expect(goldenOf(read('nope ='))).toEqual({ err: { code: 'not_toml', at: '', key: '' } });
    const g = goldenOf(read(LEAD_DEV_REVIEW_TOML)) as { ok: { steps: unknown[] } };
    expect(g.ok.steps[4]).toEqual({ id: 'tests-passed', kind: 'branch', if_true: { to: 5, note: null, tail: false, max: null, exhausted: null },
      if_false: { to: 1, note: 'The tests failed. Their output is below.', tail: true, max: 3, exhausted: null } });
  });
});
