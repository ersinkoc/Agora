// A terminal fixture that emits Claude Code-shaped records without depending on shell utilities.
const { appendFileSync, writeFileSync } = require('node:fs');
const { createInterface } = require('node:readline');

const file = process.argv[2];
const record = value => `${JSON.stringify(value)}\n`;
const put = value => appendFileSync(file, record(value));
const human = (content, timestamp = '2026-12-10T10:00:00.000Z') => ({ type: 'user', userType: 'external', timestamp, origin: { kind: 'human' }, message: { role: 'user', content } });
const says = (content, timestamp = '2026-12-10T10:00:01.000Z') => ({ type: 'assistant', userType: 'external', timestamp, message: { role: 'assistant', content } });
const result = (tool_use_id, content, timestamp) => ({ type: 'user', userType: 'external', timestamp, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id, content }] } });

writeFileSync(file, record({ type: 'usage', cwd: process.cwd(), model: 'm', in: 1, out: 1 }));
put(human('fix the parser'));
put(says([{ type: 'text', text: 'Looking at the parser first.' }]));

const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
input.on('line', function receive(line) {
  if (!line.trim()) return;
  input.off('line', receive);
  put(human(line, '2026-12-10T10:01:00.000Z'));
  put(says([{ type: 'tool_use', id: 'toolu_1', name: 'Bash', input: { command: 'cargo test -p parser' } }], '2026-12-10T10:01:01.000Z'));
  put(result('toolu_1', 'test result: ok. 12 passed', '2026-12-10T10:01:04.000Z'));
  put(says([{ type: 'tool_use', id: 'toolu_2', name: 'Edit', input: { file_path: 'src/parser.rs', old_string: 'old_rule()', new_string: 'new_rule()' } }], '2026-12-10T10:01:04.500Z'));
  put({ ...result('toolu_2', 'The file src/parser.rs has been updated successfully.', '2026-12-10T10:01:04.800Z'),
    toolUseResult: { filePath: 'src/parser.rs', structuredPatch: [{ oldStart: 7, oldLines: 3, newStart: 7, newLines: 3, lines: [' fn parse() {', '-    old_rule()', '+    new_rule()', ' }'] }] } });
  put(says([{ type: 'text', text: 'Fixed, and the old tests still pass.' }], '2026-12-10T10:01:05.000Z'));
});
console.log('ready');
