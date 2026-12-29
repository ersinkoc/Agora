import protobuf from 'protobufjs/minimal.js';

// The protocol's messages from a table (t-16954): `codecTable.ts` puts most of the generated classes in rows at build time, and here each
// row becomes the class it was: the same constructor, defaults, presence, `create`, `encode` and `decode`, down to which error a cut or damaged
// message gives. Only the build uses it; in tests and `npm run dev` the generated file runs as it is. Unknown fields are left out, as there.

type Message = Record<string, unknown>;
interface MessageClass {
  new (properties?: Message): Message;
  create?: (properties?: Message) => Message;
  encode?: (message: Message, writer?: protobuf.Writer, depth?: number) => protobuf.Writer;
  decode?: (reader: protobuf.Reader | Uint8Array, length?: number, end?: number, depth?: number, target?: Message) => Message;
}
type Types = Record<string, unknown>;
interface Field { name: string; id: number; type: string; ref: string; many: '' | '*' | '%'; oneof: string; wire: number }

const { Reader, Writer } = protobuf;
// Used by the generated code too, and not in protobufjs' types.
const util = protobuf.util as typeof protobuf.util & { recursionLimit: number; makeProp: (o: object, key: string) => void };
/** What the generated code calls on a reader and protobufjs' types leave out. */
type Input = protobuf.Reader & { tag: () => number; size: () => number; stringVerify: () => string };
const limits = Reader as unknown as { recursionLimit: number };
const longZero = util.Long ? (util.Long as unknown as { fromBits: (low: number, high: number, unsigned: boolean) => unknown }).fromBits(0, 0, true) : 0;
const isLong = (v: unknown) => { const x = v as number | { low: number; high: number }; return typeof x === 'object' ? x.low || x.high : x !== 0; };
/** The reader's and the writer's methods for a list of numbers in one piece. */
const PACKED = { l: 'uint64s', o: 'bools', i: 'int32s', u: 'uint32s', n: 'sint32s', d: 'doubles', L: 'int64s', f: 'fixed64s' } as const;
type Packed = Record<(typeof PACKED)[keyof typeof PACKED], (values: unknown) => unknown>;

export function messageTable(types: Types, rows: string, enums: string): void {
  for (const text of enums.split(';')) {
    if (!text) continue;
    const [name, prefix, list] = text.split(':') as [string, string, string];
    const byId = Object.create(null) as Record<number, string>, values = Object.create(byId) as Record<string, number>;
    let id = 0;
    for (const word of list.split(',')) {
      const at = word.indexOf('=');
      if (at > 0) id = +word.slice(0, at);
      values[byId[id] = prefix + word.slice(at + 1)] = id++;
    }
    types[name] = values;
  }
  for (const text of rows.split(';')) {
    const [, name, reads, sends, makes, list] = /^(\w+)(<?)(>?)(\+?) (.*)$/.exec(text) as unknown as [string, string, string, string, string, string];
    types[name] = messageClass(types, list ? list.split(',') : [], !!reads, !!sends, !!makes);
  }
}

function messageClass(types: Types, list: string[], reads: boolean, sends: boolean, makes: boolean): MessageClass {
  const fields: Field[] = [], byId: Field[] = [], held: Field[] = [];
  const Class = function (this: Message, properties?: Message) {
    for (const f of held) this[f.name] = f.many === '*' ? [] : {};
    if (properties) for (const key of Object.keys(properties)) if (properties[key] != null && key !== '__proto__') this[key] = properties[key];
  } as unknown as MessageClass;
  const own = Class.prototype as Message, groups: Record<string, string[]> = Object.create(null);
  let id = 0;
  for (const text of list) {
    const [, number, name, kind = 's', many, one] = /^(\d*)([\w$]+)(?::(\w+))?([*%]?)(\?|!\w+)?$/.exec(text) as unknown as [string, string, string, string | undefined, Field['many'], string | undefined];
    id = number ? +number : id + 1;
    // A message's name is longer than a scalar's letter.
    const ref = kind.length > 1 ? kind : '', type = ref ? 'm' : kind;
    const oneof = !one ? '' : one === '?' ? `_${name}` : one.slice(1);
    const f: Field = { name, id, type, ref, many, oneof, wire: ref || type === 's' || type === 'b' ? 2 : type === 'd' || type === 'f' ? 1 : 0 };
    fields.push(f);
    byId[id] = f;
    if (many) held.push(f);
    if (oneof) (groups[oneof] ??= []).push(name);
    own[name] = many === '*' ? util.emptyArray : many ? util.emptyObject : ref || oneof ? null
      : type === 's' ? '' : type === 'b' ? util.newBuffer([]) : type === 'o' ? false : type === 'l' ? longZero : 0;
  }
  for (const [group, names] of Object.entries(groups)) Object.defineProperty(own, group, { get: util.oneOfGetter(names), set: util.oneOfSetter(names) });
  fields.sort((a, b) => a.id - b.id); // sent by number, whatever the schema's order
  const encode: MessageClass['encode'] = (message, writer, depth) => send(types, fields, message, writer, depth);
  const decode: MessageClass['decode'] = (reader, length, end, depth, target) => read(types, Class, byId, reader, length, end, depth, target);
  return Object.assign(Class, makes && { create: (properties?: Message) => new Class(properties) }, sends && { encode }, reads && { decode });
}

function send(types: Types, fields: Field[], message: Message, given?: protobuf.Writer, depth = 0): protobuf.Writer {
  const writer = given || Writer.create();
  if (depth > util.recursionLimit) throw Error('max depth exceeded');
  const inner = (f: Field, value: unknown, tag: number) => {
    const { encode } = types[f.ref] as MessageClass;
    encode!(value as Message, writer.uint32(tag).fork(), depth + 1).ldelim();
  };
  for (const f of fields) {
    const value = message[f.name], tag = f.id << 3 | f.wire;
    if (value == null) continue;
    if (f.many === '*') {
      const all = value as unknown[];
      if (!all.length) continue;
      if (f.wire !== 2) (writer.uint32(f.id << 3 | 2) as unknown as Packed)[PACKED[f.type as keyof typeof PACKED]](all);
      else for (const x of all) if (f.ref) inner(f, x, tag); else one(writer.uint32(tag), f.type, x);
    } else if (f.many) {
      const map = value as Message;
      for (const key of Object.keys(map)) {
        writer.uint32(tag).fork().uint32(10).string(key);
        if (f.ref) inner(f, map[key], 18); else writer.uint32(18).string(map[key] as string);
        writer.ldelim();
      }
    } else if (f.ref) inner(f, value, tag);
    else if (f.oneof || isSet(f.type, value)) one(writer.uint32(tag), f.type, value);
  }
  return writer;
}

/** Whether a field without presence is sent: it is not its default. */
function isSet(type: string, value: unknown): unknown {
  switch (type) {
    case 's': return value !== '';
    case 'b': return (value as Uint8Array).length;
    case 'o': return value !== false;
    case 'l': return isLong(value);
    case 'd': return !Object.is(value, 0);
    default: return value !== 0;
  }
}

function one(writer: protobuf.Writer, type: string, value: unknown): void {
  switch (type) {
    case 's': writer.string(value as string); break;
    case 'b': writer.bytes(value as Uint8Array); break;
    case 'o': writer.bool(value as boolean); break;
    case 'i': writer.int32(value as number); break;
    case 'u': writer.uint32(value as number); break;
    case 'n': writer.sint32(value as number); break;
    case 'l': writer.uint64(value as number); break;
    case 'L': writer.int64(value as number); break;
    case 'd': writer.double(value as number); break;
    default: writer.fixed64(value as number);
  }
}

function scalar(reader: Input, type: string): unknown {
  switch (type) {
    case 's': return reader.stringVerify();
    case 'b': return reader.bytes();
    case 'o': return reader.bool();
    case 'i': return reader.int32();
    case 'u': return reader.uint32();
    case 'n': return reader.sint32();
    case 'l': return reader.uint64();
    case 'L': return reader.int64();
    case 'd': return reader.double();
    default: return reader.fixed64();
  }
}

/** Skipping a group counts its depth, which protobufjs' types leave out. */
const skip = (reader: protobuf.Reader, wire: number, depth: number, id: number) => (reader.skipType as (wire: number, depth: number, id: number) => unknown)(wire, depth, id);
const OUT = 'index out of range';

function read(types: Types, Class: MessageClass, byId: Field[], from: protobuf.Reader | Uint8Array, length?: number, stop?: number, depth = 0, target?: Message): Message {
  const reader = (from instanceof Reader ? from : Reader.create(from)) as Input;
  if (depth > limits.recursionLimit) throw Error('max depth exceeded');
  let end = reader.len;
  const back = end;
  if (length !== undefined) {
    end = reader.pos + length;
    if (end > back) throw RangeError(OUT);
    reader.len = end;
  }
  const message = target || new Class();
  const inner = (f: Field, into?: unknown) => {
    const { decode } = types[f.ref] as MessageClass;
    return decode!(reader, reader.size(), undefined, depth + 1, into as Message | undefined);
  };
  while (reader.pos < end) {
    const tag = reader.tag();
    if (tag === stop) { stop = undefined; break; }
    const wire = tag & 7, id = tag >>> 3, f = byId[id];
    if (f && (wire === f.wire || (f.many === '*' && wire === 2))) {
      const { name } = f;
      if (f.many === '*') {
        const held = message[name] as unknown[] | undefined, all = held && held.length ? held : (message[name] = []) as unknown[];
        if (wire !== f.wire) (reader as unknown as Packed)[PACKED[f.type as keyof typeof PACKED]](all);
        else all.push(f.ref ? inner(f) : scalar(reader, f.type));
      } else if (f.many) entry(f, message, reader, depth, types, inner);
      else {
        const value = f.ref ? inner(f, message[name]) : scalar(reader, f.type);
        if (f.ref || f.oneof) {
          message[name] = value;
          if (f.oneof) message[f.oneof] = name;
        } else if (f.type === 's' || f.type === 'b' ? (value as string).length : f.type === 'l' ? isLong(value) : f.type === 'd' ? !Object.is(value, 0) : value) message[name] = value;
        else delete message[name];
      }
      continue;
    }
    skip(reader, wire, depth, id);
  }
  if (length !== undefined) {
    if (reader.pos !== end) throw RangeError(OUT);
    reader.len = back;
  }
  if (stop !== undefined) throw Error('missing end group');
  return message;
}

/** One entry of a map, whose keys are strings and whose values are strings or messages. */
function entry(f: Field, message: Message, reader: Input, depth: number, types: Types, inner: (f: Field, into?: unknown) => Message): void {
  if (message[f.name] === util.emptyObject) message[f.name] = {};
  const map = message[f.name] as Message, back = reader.len, end = reader.size() + reader.pos;
  if (end > back) throw RangeError(OUT);
  reader.len = end;
  let key = '', value: unknown = f.ref ? null : '';
  while (reader.pos < end) {
    const tag = reader.tag(), wire = tag & 7, id = tag >>> 3;
    if (id === 1 && wire === 2) key = scalar(reader, 's') as string;
    else if (id === 2 && wire === 2) value = f.ref ? inner(f, value) : scalar(reader, 's');
    else skip(reader, wire, depth, id);
  }
  if (reader.pos !== end) throw RangeError(OUT);
  reader.len = back;
  if (key === '__proto__') util.makeProp(map, key);
  map[key] = f.ref ? value || new (types[f.ref] as new () => Message)() : value;
}
