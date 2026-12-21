// A terminal fixture shaped like Claude Code 2.1.352 when it moves a running conversation into a new file (t-12333). It writes one
// usage line under the id the node launched it with (`--session-id <id>`, in `<dir>/<id>.jsonl`). Once `<dir>/move-<id>` exists, it
// starts a new file under a new id: first a copy of the old line (`fork` says so), then a line of its own after a model switch. Every
// line keeps the launch id in `sid`, as Claude Code keeps it in `session_id`.
const { appendFileSync, existsSync, writeFileSync } = require('node:fs');
const { join } = require('node:path');
const { randomUUID } = require('node:crypto');

const dir = process.argv[2];
const at = process.argv.indexOf('--session-id');
const id = at > 0 ? process.argv[at + 1] : '';
if (!dir || !/^[0-9a-f-]{36}$/.test(id)) {
  console.log('no session id');
  process.exit(2);
}
const record = (value) => `${JSON.stringify(value)}\n`;
const first = { type: 'assistant', cwd: process.cwd(), sid: id, model: 'model-before', id: `m1-${id}`, in: 10, out: 1 };
writeFileSync(join(dir, `${id}.jsonl`), record(first));
console.log('ready');
const wait = setInterval(() => {
  if (!existsSync(join(dir, `move-${id}`))) return;
  clearInterval(wait);
  const moved = join(dir, `${randomUUID()}.jsonl`);
  writeFileSync(moved, record({ ...first, fork: { sessionId: id, messageUuid: first.id } }));
  appendFileSync(moved, record({ type: 'assistant', cwd: process.cwd(), sid: id, model: 'model-after', id: `m2-${id}`, in: 7, out: 1 }));
  console.log('moved');
}, 200);
setInterval(() => {}, 1 << 30);
