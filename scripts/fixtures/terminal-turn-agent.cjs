// A terminal agent whose turn a test drives by files (scripts/e2e-phone-activity.mjs): it writes Claude Code-shaped records to its session
// file, runs the hooks file's commands as Claude Code does, and logs every size its terminal is given.
const { appendFileSync, existsSync, readFileSync, writeFileSync } = require('node:fs');
const { spawn } = require('node:child_process');
const { join } = require('node:path');

const [dir, session, tool] = process.argv.slice(2);
const hooks = JSON.parse(readFileSync(process.argv[process.argv.indexOf('--settings') + 1], 'utf8')).hooks;
const put = value => appendFileSync(session, `${JSON.stringify(value)}\n`);
const at = () => new Date().toISOString();
const person = content => put({ type: 'user', userType: 'external', timestamp: at(), origin: { kind: 'human' }, message: { role: 'user', content } });
const agent = content => put({ type: 'assistant', userType: 'external', timestamp: at(), message: { role: 'assistant', content } });
const size = () => appendFileSync(join(dir, 'sizes'), `${process.stdout.columns}x${process.stdout.rows}\n`);
const hook = (event, more = {}) => {
  for (const entry of hooks[event] ?? []) for (const { command } of entry.hooks) {
    const child = spawn('sh', ['-c', command], { stdio: ['pipe', 'pipe', 'ignore'] });
    let out = '';
    child.stdout.on('data', d => { out += d; });
    child.on('close', () => appendFileSync(join(dir, 'hooks'), `${event}:${out.trim()}\n`));
    child.stdin.end(JSON.stringify({ session_id: 'phone-activity', hook_event_name: event, ...more }));
  }
};
const call = id => ({ tool_name: tool, tool_use_id: id, tool_input: {} });
const steps = {
  begin: () => { person('tidy the settings'); hook('UserPromptSubmit'); setTimeout(() => hook('PreToolUse', call('toolu_1')), 300); },
  gap: () => hook('PostToolUse', call('toolu_1')),
  edit: () => hook('PreToolUse', call('toolu_2')),
  ask: () => hook('PermissionRequest', call('toolu_2')),
  goon: () => { hook('PostToolUse', call('toolu_2')); setTimeout(() => hook('PreToolUse', call('toolu_3')), 300); },
  end: () => { hook('PostToolUse', call('toolu_3')); agent([{ type: 'text', text: 'Done.' }]); setTimeout(() => hook('Stop'), 300); },
};

// Three ordinary turns with no request taking space. Use distinct tool calls and wait for each Stop in the driver.
for (let n = 1; n <= 3; n++) {
  const id = 'toolu_plain_' + n;
  steps['work' + n] = () => {
    person('check ' + n);
    hook('UserPromptSubmit');
    setTimeout(() => hook('PreToolUse', call(id)), 300);
  };
  steps['idle' + n] = () => {
    hook('PostToolUse', call(id));
    agent([{ type: 'text', text: 'Checked ' + n }]);
    setTimeout(() => hook('Stop'), 300);
  };
}

writeFileSync(session, `${JSON.stringify({ type: 'usage', cwd: process.cwd(), model: 'm', in: 1, out: 1 })}\n`);
process.stdout.on('resize', size);
size();
console.log('ready');
const done = new Set();
setInterval(() => {
  for (const [name, run] of Object.entries(steps)) if (!done.has(name) && existsSync(join(dir, `do-${name}`))) { done.add(name); run(); console.log(name); }
}, 50);
process.stdin.resume();
