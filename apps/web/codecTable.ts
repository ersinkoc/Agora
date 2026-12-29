// The generated protobuf classes as one table (t-16954). protobufjs writes a reader and a writer out for every message, field by field:
// 82 kB of the window. Here, in the build only, a class becomes one row of names, numbers and types, and `src/net/messageTable.ts` makes
// the class from it in the window, with the same behaviour. What is read or sent often stays written out (WRITTEN_OUT).
//
// A row is taken only when the generated code, written again from that row, is the generated code: so a line this file does not know, from
// a new protobufjs or a new kind of field, stops the build. `codecTable.test.ts` compares both forms of every message as well.

/** Read or sent often, or many at once: the table is up to 1.8 times as slow for them (docs/design/performance.md). A name here that the
 *  generated code does not have stops the build. */
export const WRITTEN_OUT: readonly string[] = [
  // Every event, and those that come many times a minute.
  'PositionedEvent', 'Event', 'AgentStateChanged', 'TaskChanged', 'TaskFlowRun', 'AgentUnreadChanged', 'AgentUsageReported', 'ApprovalResolved',
  'NodeResources', 'DiskUsage', 'AgentResources', 'JobResources', 'ChildProcess', 'MessagePosted', 'TaskFieldsChanged', 'TaskHistoryRecorded',
  'TaskHistoryEntry', 'GitStatusChanged',
  // A conversation, and what an agent does now.
  'ChatSnapshot', 'ChatEntry', 'ChatAttachment', 'PlanStep', 'ToolLocation', 'AgentActivity',
  // The connection's own.
  'Ping', 'Pong', 'RelayCredit',
  // The first snapshot: its long lists, and what each entry holds.
  'Snapshot', 'TaskSnapshot', 'TaskTransferRecord', 'TaskCheckpoint', 'TaskCheckpointCheck', 'TaskFields', 'TaskAnchor', 'TaskOwnerContext',
  'TaskPickedUp', 'TaskReview', 'TerminalSnapshot', 'AgentSnapshot', 'BrowserSeen', 'SharedItemRef', 'LaunchSetting', 'SessionConfigOption',
  'SessionOption', 'NodeSnapshot', 'SshTunnelChanged', 'StandbyReadyChanged', 'StandbyGrant', 'AgentsPauseChanged', 'AgentsPauseRow', 'JobChanged',
  'NodeTyping', 'NodeCapabilities', 'AgentWorkspaceBound', 'WorkspaceHeldChanged',
];

/** A field's letter in a row, its method on protobufjs' reader and writer, its wire type, and the default as the generated code has it. */
const SCALARS: Record<string, { call: string; wire: number; none: string }> = {
  s: { call: 'string', wire: 2, none: '""' }, b: { call: 'bytes', wire: 2, none: '$util.newBuffer([])' }, o: { call: 'bool', wire: 0, none: 'false' },
  i: { call: 'int32', wire: 0, none: '0' }, u: { call: 'uint32', wire: 0, none: '0' }, n: { call: 'sint32', wire: 0, none: '0' },
  l: { call: 'uint64', wire: 0, none: '$longZero' }, d: { call: 'double', wire: 1, none: '0' },
  // Only as a oneof's member (int64) and as a list (fixed64) so far; elsewhere their test for zero is not written below.
  L: { call: 'int64', wire: 0, none: '' }, f: { call: 'fixed64', wire: 1, none: '' },
};
const LETTER: Record<string, string> = Object.fromEntries(Object.entries(SCALARS).map(([letter, s]) => [s.call, letter]));

interface Field { name: string; id: number; type: string; ref?: string; many: '' | 'list' | 'map'; oneof?: string }
interface Row { name: string; reads: boolean; sends: boolean; makes: boolean; fields: Field[] }

const TYPE = /^ {8}v1\.(\w+) = \(function\(\) \{\n([^]*?)^ {8}\}\)\(\);\n/gm;
const COMMENT = /\/\*[^]*?\*\/|^ *\/\/.*$/gm;
/** The code without comments, spaces and the other way to write a property. */
const bare = (code: string) => code.replace(COMMENT, '').replace(/\["([\w$]+)"\]/g, '.$1').replace(/\s+/g, '');
const fail = (name: string, why: string) => new Error(`codecTable: ${name}: ${why}; read the generated code again before changing this`);

/** The class as protobufjs writes it out, from its row. Only compared, through `bare`, never run. */
function written({ name, reads, sends, makes, fields }: Row): string {
  const root = '$root.agora.v1.';
  const byId = [...fields].sort((a, b) => a.id - b.id);
  const own = (f: Field) => `message.${f.name}`;
  const none = (f: Field) => f.many === 'list' ? '$util.emptyArray' : f.many === 'map' ? '$util.emptyObject' : f.ref || f.oneof ? 'null' : SCALARS[f.type]!.none;
  const wire = (f: Field) => (f.ref ? 2 : SCALARS[f.type]!.wire);
  const from = (f: Field) => { const { call } = SCALARS[f.type]!; return `reader.${call === 'string' ? 'stringVerify' : call}()`; };
  const send = (f: Field) => {
    const v = own(f), tag = `writer.uint32(${(f.id << 3 | wire(f)) >>> 0})`, packed = `writer.uint32(${(f.id << 3 | 2) >>> 0})`;
    const call = f.ref ? '' : SCALARS[f.type]!.call;
    if (f.many === 'map') {
      return `if (${v} != null) for (let keys = $Object.keys(${v}), i = 0; i < keys.length; ++i) ${f.ref ? '{' : ''}
        ${packed}.fork().uint32(10).string(keys[i])` + (f.ref
        ? `; ${root}${f.ref}.encode(${v}[keys[i]], writer.uint32(18).fork(), _depth + 1).ldelim().ldelim(); }`
        : `.uint32(18).string(${v}[keys[i]]).ldelim();`);
    }
    if (f.many) {
      return `if (${v} != null && ${v}.length) ` + (wire(f) !== 2 ? `${packed}.${call}s(${v});` : `for (let i = 0; i < ${v}.length; ++i) `
        + (f.ref ? `${root}${f.ref}.encode(${v}[i], ${tag}.fork(), _depth + 1).ldelim();` : `${tag}.${call}(${v}[i]);`));
    }
    if (f.ref) return `if (${v} != null) ${root}${f.ref}.encode(${v}, ${tag}.fork(), _depth + 1).ldelim();`;
    const test = f.oneof ? '' : f.type === 'b' ? ` && ${v}.length` : f.type === 'l' ? ` && $long(${v})` : f.type === 'd' ? ` && !$Object.is(${v}, 0)` : ` && ${v} !== ${none(f)}`;
    return `if (${v} != null${test}) ${tag}.${call}(${v});`;
  };
  const read = (f: Field) => {
    const v = own(f), list = `if (!(${v} && ${v}.length)) ${v} = [];`, unless = `if (wireType !== ${wire(f)}) break;`;
    const inner = (last: string) => `${root}${f.ref}.decode(reader, reader.size(), $undefined, _depth + 1${last})`;
    if (f.many === 'map') {
      return `${unless.replace(/\d/, '2')} if (${v} === $util.emptyObject) ${v} = {};
        let end2 = reader.size() + reader.pos; if (end2 > reader.len) throw $RangeError("index out of range"); reader.len = end2;
        key = ""; value = ${f.ref ? 'null' : '""'};
        while (reader.pos < end2) { let tag2 = reader.tag(); wireType = tag2 & 7; switch (tag2 >>>= 3) {
          case 1: if (wireType !== 2) break; key = reader.stringVerify(); continue;
          case 2: if (wireType !== 2) break; value = ${f.ref ? inner(', value') : from(f)}; continue; }
          reader.skipType(wireType, _depth, tag2); }
        if (reader.pos !== end2) throw $RangeError("index out of range"); reader.len = end;
        if (key === "__proto__") $util.makeProp(${v}, key);
        ${v}[key] = value${f.ref ? ` || new ${root}${f.ref}()` : ''};`;
    }
    if (f.many) {
      return (wire(f) !== 2 ? `if (wireType === 2) { ${list} reader.${SCALARS[f.type]!.call}s(${v}); continue; }` : '')
        + `${unless} ${list} ${v}.push(${f.ref ? inner('') : from(f)});`;
    }
    const chosen = f.oneof ? `message.${f.oneof} = "${f.name}";` : '';
    if (f.ref) return `${unless} ${v} = ${inner(`, ${v}`)}; ${chosen}`;
    if (f.oneof) return `${unless} ${v} = ${from(f)}; ${chosen}`;
    const test = f.type === 's' || f.type === 'b' ? `(value = ${from(f)}).length` : f.type === 'd' ? `!$Object.is(value = ${from(f)}, 0)`
      : f.type === 'l' ? `typeof (value = ${from(f)}) === "object" ? value.low || value.high : value !== 0` : `value = ${from(f)}`;
    return `${unless} if (${test}) ${v} = value; else delete ${v};`;
  };
  const groups = new Map<string, string[]>();
  for (const f of fields) if (f.oneof) groups.set(f.oneof, [...groups.get(f.oneof) ?? [], f.name]);
  const vars = ['end', 'message', ...(fields.some((f) => f.many === 'map') ? ['key'] : []),
    ...(fields.some((f) => f.many === 'map' || (!f.many && !f.oneof)) ? ['value'] : [])];
  return `const ${name} = function (properties) {
      ${fields.filter((f) => f.many).map((f) => `this.${f.name} = ${f.many === 'list' ? '[]' : '{}'};`).join('')}
      if (properties) for (let keys = $Object.keys(properties), i = 0; i < keys.length; ++i)
        if (properties[keys[i]] != null && keys[i] !== "__proto__") this[keys[i]] = properties[keys[i]]; };
    ${fields.map((f) => `${name}.prototype.${f.name} = ${none(f)};`).join('')}
    ${groups.size ? 'let $oneOfFields;' : ''}
    ${[...groups].map(([group, names]) => `$Object.defineProperty(${name}.prototype, "${group}", {
      get: $util.oneOfGetter($oneOfFields = [${names.map((n) => `"${n}"`).join()}]), set: $util.oneOfSetter($oneOfFields) });`).join('')}
    ${makes ? `${name}.create = function(properties) { return new ${name}(properties); };` : ''}
    ${sends ? `${name}.encode = function (message, writer, _depth) {
      if (!writer) writer = $Writer.create(); if (_depth === $undefined) _depth = 0;
      if (_depth > $util.recursionLimit) throw $Error("max depth exceeded"); ${byId.map(send).join('')} return writer; };` : ''}
    ${reads ? `${name}.decode = function (reader, length, _end, _depth, _target) {
      if (!(reader instanceof $Reader)) reader = $Reader.create(reader); if (_depth === $undefined) _depth = 0;
      if (_depth > $Reader.recursionLimit) throw $Error("max depth exceeded"); let ${vars.join(', ')};
      if (length === $undefined) end = reader.len;
      else { end = reader.pos + length; if (end > reader.len) throw $RangeError("index out of range"); length = reader.len; reader.len = end; }
      message = _target || new ${root}${name}();
      while (reader.pos < end) { let start = reader.pos; let tag = reader.tag(); if (tag === _end) { _end = $undefined; break; }
        ${fields.length ? `let wireType = tag & 7; switch (tag >>>= 3) { ${fields.map((f) => `case ${f.id}: { ${read(f)} continue; }`).join('')} }
        reader.skipType(wireType, _depth, tag); }` : 'reader.skipType(tag & 7, _depth, tag); }'}
      if (length !== $undefined) { if (reader.pos !== end) throw $RangeError("index out of range"); reader.len = length; }
      if (_end !== $undefined) throw $Error("missing end group"); return message; };` : ''}
    return ${name};`;
}

/** What the class says of its fields; `written` holds it against the code. */
function rowOf(name: string, code: string): Row {
  const part = (method: string) => code.match(new RegExp(String.raw`^ {12}[\w$]+\.${method} = function[^]*?^ {12}\};\n`, 'm'))?.[0];
  const oneofs = new Map<string, string>();
  for (const [, group, names] of code.matchAll(/defineProperty\([\w$]+\.prototype, "(\w+)", \{\s*get: \$util\.oneOfGetter\(\$oneOfFields = \[(.*?)\]\)/g)) {
    for (const [, member] of names!.matchAll(/"([\w$]+)"/g)) oneofs.set(member!, group!);
  }
  const facts = new Map<string, Pick<Field, 'id' | 'type' | 'ref' | 'many'>>();
  const about = (id: number, text: string, sent: boolean) => {
    const field = text.match(/message(?:\.([\w$]+)|\["([\w$]+)"\])/);
    const key = field?.[1] ?? field?.[2];
    if (!key) throw fail(name, `field ${id} names no property`);
    const ref = text.match(/\$root\.agora\.v1\.([\w.]+)\.(?:en|de)code\(/)?.[1];
    const call = (sent ? text.match(/uint32\(\/\*.*?\*\/\d+\)\.(\w+)\(/) : text.match(/reader\.(?!skipType|size|tag)(\w+)\(/))?.[1]?.replace(/Verify$/, '');
    const map = /\$Object\.keys\(|\bend2\b/.test(text);
    // A list of numbers goes packed, by the method's plural.
    const type = ref ? 'm' : map ? 's' : LETTER[call ?? ''] ?? LETTER[call?.replace(/s$/, '') ?? ''];
    if (!type) throw fail(name, `${key} is of a type the table does not have (${call})`);
    facts.set(key, { id, type, ref, many: map ? 'map' : (sent ? /\bfor \(/.test(text) || !LETTER[call ?? ''] && !ref : /\.push\(/.test(text)) ? 'list' : '' });
  };
  const encode = part('encode'), decode = part('decode');
  for (const [, body, id] of encode?.matchAll(/^ {16}(if \(message.* != null[^]*?\/\* id (\d+), [^]*?;\n)(?= {16}\S)/gm) ?? []) about(+id!, body!, true);
  for (const [, id, body] of decode?.matchAll(/^ {20}case (\d+): \{\n([^]*?)^ {24}\}\n/gm) ?? []) about(+id!, body!, false);
  const fields = [...code.matchAll(/^ {12}[\w$]+\.prototype(?:\.([\w$]+)|\["([\w$]+)"\]) = /gm)].map(([, a, b]) => {
    const field = (a ?? b)!, fact = facts.get(field);
    if (!fact) throw fail(name, `${field} is neither read nor sent`);
    return { name: field, oneof: oneofs.get(field), ...fact };
  });
  return { name, reads: !!decode, sends: !!encode, makes: !!part('create'), fields };
}

/** `Name<>+ first,second:u,7third:Other*?`: `<` it is read, `>` it is sent, `+` it has `create`; a field has its number when it is not one after the last's, its type
 *  when it is no string (a letter, or another message's name), `*` a list, `%` a map, `?` its own presence, `!name` a oneof's member. */
function rowText({ name, reads, sends, makes, fields }: Row): string {
  let last = 0;
  const list = fields.map((f) => {
    const id = f.id === last + 1 ? '' : f.id;
    last = f.id;
    return `${id}${f.name}${f.type === 's' ? '' : `:${f.ref ?? f.type}`}${{ '': '', list: '*', map: '%' }[f.many]}${!f.oneof ? '' : f.oneof === `_${f.name}` ? '?' : `!${f.oneof}`}`;
  });
  return `${name}${reads ? '<' : ''}${sends ? '>' : ''}${makes ? '+' : ''} ${list.join()}`;
}

/** `Name:PREFIX_:FIRST,SECOND,7=THIRD`: an enum's names by number, one after the other unless said. */
function enumText(name: string, code: string): string {
  const all = [...code.matchAll(/values\[valuesById\[(-?\d+)\] = "(\w+)"\] = \1;/g)].map(([, id, word]) => ({ id: +id!, word: word! }));
  if (bare(code) !== bare(`const valuesById = $Object.create(null), values = $Object.create(valuesById);
    ${all.map((x) => `values[valuesById[${x.id}] = "${x.word}"] = ${x.id};`).join('')} return values;`) || !all.length) throw fail(name, 'an enum of another shape');
  let same = all[0]!.word;
  while (!all.every((x) => x.word.startsWith(same))) same = same.slice(0, -1);
  same = same.slice(0, same.lastIndexOf('_') + 1);
  let last = -1;
  return `${name}:${same}:${all.map((x) => { const id = x.id === last + 1 ? '' : `${x.id}=`; last = x.id; return id + x.word.slice(same.length); }).join()}`;
}

/** The generated module with its classes and enums as a table, but for `keep`; how many went and which stayed. */
export function tableCodecs(code: string, keep: readonly string[] = WRITTEN_OUT): { code: string; rows: string[]; enums: string[]; stayed: string[] } {
  const names = new Set([...code.matchAll(TYPE)].map((m) => m[1]!));
  const gone = keep.filter((name) => !names.has(name));
  if (gone.length) throw new Error(`codecTable: WRITTEN_OUT names ${gone.join(', ')}, which the generated code does not have`);
  const rows: string[] = [], enums: string[] = [], stayed: string[] = [];
  const out = code.replace(TYPE, (all, name: string, body: string) => {
    // Written out as well: a class with a type of its own inside, and one the window only names, with no reader or writer to tell its fields.
    const nested = /^ {12}[\w$]+\.\w+ = \(function/m.test(body);
    if (keep.includes(name) || nested || (!/\bvaluesById\b/.test(body) && !/^ {12}[\w$]+\.(?:en|de)code = function/m.test(body))) { stayed.push(name); return all; }
    if (/\bvaluesById\b/.test(body)) { enums.push(enumText(name, body)); return ''; }
    const row = rowOf(name, body);
    if (bare(written(row)) !== bare(body)) throw fail(name, 'its code is not what its row says');
    rows.push(rowText(row));
    return '';
  });
  const end = '        return v1;\n';
  if (out.split(end).length !== 2 || rows.length < 100) throw new Error('codecTable: the generated code has another shape; update the pattern');
  return {
    code: `import { messageTable } from "../net/messageTable";\n${out.replace(end, () => `        messageTable(v1, ${JSON.stringify(rows.join(';'))}, ${JSON.stringify(enums.join(';'))});\n${end}`)}`,
    rows, enums, stayed,
  };
}
