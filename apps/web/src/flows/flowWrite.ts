// t-6175 (ADR-0169 phase (b)): a flow written back as TOML, so the visual editor edits the same text Set up a flow signs. One canonical form:
// the document's keys, then each step's `id` and `kind`, its own keys in the format's order (docs/specs/flows.md), then its edges. A default
// the reading fills in (a take's `todo` column, a check's `.` folder and 600-second limit) and an absent loop `max` are left out. An edge
// with nothing but its target is the target's id; any other is an inline table. `readFlow` of the result gives the same flow, and so does
// `agora_core::flow::parse` (the `ok-written-*` fixtures in `schema/fixtures/flows/` are this writer's output, read by both). Comments in a
// pasted text are not kept: the editor says so before its first change. Pure: no I/O.
import type { Flow, FlowEdge, FlowStep } from './flow';
import { DEFAULT_TIMEOUT_S } from './flowRead';

/** A TOML basic string: `"`, `\` and every control character escaped (TOML allows none but tab unescaped, and no U+007F). A lone
 *  surrogate, which no text the reading took can hold, is written as U+FFFD, as encoding it to UTF-8 would. */
export function tomlString(s: string): string {
  let out = '"';
  for (const ch of s) {
    const c = ch.codePointAt(0)!;
    if (ch === '"') out += '\\"';
    else if (ch === '\\') out += '\\\\';
    else if (ch === '\n') out += '\\n';
    else if (ch === '\r') out += '\\r';
    else if (ch === '\t') out += '\\t';
    else if (c < 0x20 || c === 0x7f) out += `\\u${c.toString(16).toUpperCase().padStart(4, '0')}`;
    else if (c >= 0xd800 && c <= 0xdfff) out += '�';
    else out += ch;
  }
  return `${out}"`;
}

/** A metric's bound: an integer when it is a whole number TOML can hold as one, else a float that reads back as the same number. */
function tomlNumber(n: number): string {
  // TOML's integer 0 (what String(-0) writes) reads back as +0; keep the sign with a float literal.
  if (Object.is(n, -0)) return '-0.0';
  if (Number.isSafeInteger(n)) return String(n);
  const s = String(n);
  return /[.eE]/.test(s) ? s : n.toExponential();
}

const inline = (pairs: [string, string][]): string => `{ ${pairs.map(([k, v]) => `${k} = ${v}`).join(', ')} }`;

/** An edge: the target's id alone, or `{ to, note, tail, max, exhausted }` with only what it has. */
function edge(flow: Flow, e: FlowEdge): string {
  const to = tomlString(flow.steps[e.to]!.id);
  const pairs: [string, string][] = [['to', to]];
  if (e.note !== undefined) pairs.push(['note', tomlString(e.note)]);
  if (e.tail) pairs.push(['tail', 'true']);
  if (e.max !== undefined) pairs.push(['max', String(e.max)]);
  if (e.exhausted) pairs.push(['exhausted', edge(flow, e.exhausted)]);
  return pairs.length === 1 ? to : inline(pairs);
}

/** A step's own keys and its edges, in the format's order, after `id` and `kind`. */
function stepLines(flow: Flow, step: FlowStep): [string, string][] {
  const e = (x: FlowEdge) => edge(flow, x);
  switch (step.kind) {
    case 'take':
      return [
        ...(step.column !== 'todo' ? [['column', tomlString(step.column)] as [string, string]] : []),
        ...(step.label !== undefined ? [['label', tomlString(step.label)] as [string, string]] : []),
        ['next', e(step.next)],
      ];
    case 'give':
      return [['slot', tomlString(step.slot)], ['next', e(step.next)]];
    case 'wait':
      return [
        ['for', tomlString(step.on)],
        ...(step.seconds !== undefined ? [['seconds', String(step.seconds)] as [string, string]] : []),
        ['next', e(step.next)],
        ...(step.givenBack ? [['given_back', e(step.givenBack)] as [string, string]] : []),
        ...(step.timeout ? [['timeout', e(step.timeout)] as [string, string]] : []),
      ];
    case 'check': {
      const lines: [string, string][] = [['argv', `[${step.argv.map(tomlString).join(', ')}]`]];
      if (step.dir !== '.') lines.push(['dir', tomlString(step.dir)]);
      if (step.timeoutS !== DEFAULT_TIMEOUT_S) lines.push(['timeout_s', String(step.timeoutS)]);
      if (step.env.length > 0) lines.push(['env', inline(step.env.map(([k, v]) => [k, tomlString(v)]))]);
      if (step.metric) {
        const m = step.metric;
        const bound: [string, string] = m.atLeast !== undefined ? ['at_least', tomlNumber(m.atLeast)] : ['at_most', tomlNumber(m.atMost!)];
        lines.push(['metric', inline([['after', tomlString(m.after)], bound])]);
      }
      lines.push(['next', e(step.next)]);
      return lines;
    }
    case 'branch':
      return [['if_true', e(step.ifTrue)], ['if_false', e(step.ifFalse)]];
    case 'move':
      return [['column', tomlString(step.column)], ['next', e(step.next)]];
    case 'message': {
      const to = 'leader' in step.to ? 'leader' : 'person' in step.to ? 'person' : step.to.slot;
      return [['to', tomlString(to)], ['text', tomlString(step.text)], ['next', e(step.next)]];
    }
    case 'ask':
      return [
        ['for', tomlString(step.on)],
        ...(step.text !== undefined ? [['text', tomlString(step.text)] as [string, string]] : []),
        ['next', e(step.next)],
        ...(step.returned ? [['returned', e(step.returned)] as [string, string]] : []),
      ];
  }
}

/** The flow as TOML text, in the one canonical form above. */
export function writeFlow(flow: Flow): string {
  let out = `format = 1\nname = ${tomlString(flow.name)}\n`;
  if (flow.atOnce !== undefined && flow.atOnce !== 1) out += `at_once = ${flow.atOnce}\n`;
  if (flow.slots.length > 0) out += `slots = [${flow.slots.map(tomlString).join(', ')}]\n`;
  for (const step of flow.steps) {
    out += `\n[[steps]]\nid = ${tomlString(step.id)}\nkind = ${tomlString(step.kind)}\n`;
    for (const [k, v] of stepLines(flow, step)) out += `${k} = ${v}\n`;
  }
  return out;
}
