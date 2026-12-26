import { describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { detailText, readDetail, titleSays, toolView, type ToolAction } from './tool';

// The node's tool-call text: `{"tool": <title>, "arguments": <raw input>}` (crates/agora-node/src/chat/texts.rs `describe`).
const call = (tool: string, args: string) => `{"tool":${JSON.stringify(tool)},"arguments":${args}}`;

describe('tool calls in words', () => {
  it('keeps the agent\'s title and picks the command as the subject', () => {
    const v = toolView(call('Run tests', '{"command":"cargo test -p agora-core","timeout":120}'));
    expect(v).toMatchObject({ action: 'run', title: 'Run tests', subject: 'cargo test -p agora-core', raw: '' });
    expect(v.details).toEqual([['command', 'cargo test -p agora-core'], ['timeout', '120']]);
  });
  it('says the action itself when the title is only an ACP kind or the fallback word', () => {
    expect(toolView(call('read', '{"path":"src/a.rs"}'))).toMatchObject({ action: 'read', title: '', subject: 'src/a.rs' });
    expect(toolView(call('execute', '{"command":["bash","-lc","ls -la"]}'))).toMatchObject({ action: 'run', title: '', subject: 'ls -la' });
    expect(toolView(call('tool', 'null'))).toMatchObject({ action: 'other', title: '', subject: '', details: [] });
  });
  it('never takes a kind from a name that is only an Object.prototype member', () => {
    // The title is the agent's own words, so it is untrusted input: `constructor` and `__proto__` are titles,
    // not kinds, and the action must stay one of the nine.
    const actions: ToolAction[] = ['read', 'edit', 'run', 'search', 'fetch', 'delete', 'move', 'think', 'other'];
    for (const tool of ['constructor', '__proto__']) {
      const v = toolView(call(tool, '{}'));
      expect(actions, tool).toContain(v.action);
      expect(v.name, tool).toBe(tool);
    }
  });
  it('takes a bare tool name for a name, not a title, so the row can say what the call did', () => {
    expect(toolView(call('Bash', '{"command":"cargo test"}'))).toMatchObject({ action: 'run', title: '', name: 'Bash', subject: 'cargo test', code: false });
    expect(toolView(call('exec_command', '{"cmd":"ls"}'))).toMatchObject({ action: 'run', title: '', name: 'exec_command', subject: 'ls' });
    expect(toolView(call('codebase-search', '{"query":"x"}'))).toMatchObject({ action: 'search', title: '', name: 'codebase-search' });
    // An ACP kind is a word for the window, not a name; a title that says more stays the agent's.
    expect(toolView(call('read', '{"path":"a.rs"}'))).toMatchObject({ title: '', name: '' });
    expect(toolView(call('Read store.ts', '{"path":"store.ts"}'))).toMatchObject({ title: 'Read store.ts', name: '' });
    expect(toolView(call('src/a.rs', '{}'))).toMatchObject({ title: 'src/a.rs', name: '' });
    // Cut short at the node's limit too.
    expect(toolView('{"tool":"Bash","arguments":{"command":"make all","x":"' + 'y'.repeat(20))).toMatchObject({ title: '', name: 'Bash', subject: 'make all' });
  });
  it('reads a call that ran code by the code\'s first line', () => {
    expect(toolView(call('exec', '{"code":"const d = 1;\\ntext(d);"}'))).toMatchObject({ action: 'run', subject: 'const d = 1;', code: true, name: 'exec' });
    expect(toolView('{"tool":"exec","arguments":{"code":"let x = 2;\\nrun(x)","y":"' + 'z'.repeat(10))).toMatchObject({ subject: 'let x = 2;', code: true });
  });
  it('tells an edit from a read by its arguments', () => {
    expect(toolView(call('Edit `src/auth.rs`', '{"file_path":"src/auth.rs","old_string":"a","new_string":"b"}')).action).toBe('edit');
    expect(toolView(call('Read src/auth.rs', '{"file_path":"src/auth.rs"}')).action).toBe('read');
    expect(toolView(call('grep', '{"pattern":"TODO","path":"src"}'))).toMatchObject({ action: 'search', subject: 'TODO' });
    expect(toolView(call('WebFetch', '{"url":"https://example.com"}'))).toMatchObject({ action: 'fetch', subject: 'https://example.com' });
  });
  it('shows arguments that are not an object as they are', () => {
    expect(toolView(call('echo', '"hi"'))).toMatchObject({ subject: 'hi', details: [['', 'hi']] });
    expect(toolView(call('many', '[1,2]')).details).toEqual([['', '[\n  1,\n  2\n]']]);
  });
  it('keeps every argument whole for the folded part', () => {
    const long = 'z'.repeat(5000);
    expect(toolView(call('Write', `{"file_path":"a.txt","content":"${long}"}`)).details).toEqual([['file_path', 'a.txt'], ['content', long]]);
  });
  it('reads a call the node cut short', () => {
    const cut = call('Write file', `{"file_path":"big.txt","content":"${'x'.repeat(200)}`).slice(0, 120);
    const v = toolView(cut);
    expect(v).toMatchObject({ action: 'edit', title: 'Write file', subject: 'big.txt', raw: '' });
    expect(v.details[0]?.[1]).toContain('"file_path"');
  });
  it('reads a call whose arguments were never JSON', () => {
    expect(toolView('{"tool":"shell","arguments":run it now}')).toMatchObject({ title: '', name: 'shell', details: [['', 'run it now']] });
    expect(toolView('{"tool":"Run it","arguments":run it now}')).toMatchObject({ title: 'Run it', name: '' });
  });
  it('falls back to the text as it came when it is not a tool call', () => {
    expect(toolView('ls -la')).toEqual({ action: 'other', title: '', subject: '', code: false, name: '', details: [], raw: 'ls -la' });
    expect(toolView('')).toMatchObject({ raw: '' , title: '' });
  });
  it('does not say the subject twice', () => {
    expect(titleSays('Read src/auth.rs', 'src/auth.rs')).toBe(true);
    expect(titleSays('Read auth.rs', '/home/dev/src/auth.rs')).toBe(true);
    expect(titleSays('Run tests', 'cargo test')).toBe(false);
    expect(titleSays('', 'x')).toBe(false);
  });
  it('has words for every action in every language', () => {
    const actions: ToolAction[] = ['read', 'edit', 'run', 'search', 'fetch', 'delete', 'move', 'think', 'other'];
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      for (const a of actions) expect(t(`tool-${a}`), `${lang} ${a}`).not.toBe(`tool-${a}`);
    }
    setLanguage('en');
  });
});

describe('approval details in words', () => {
  it('names the command or file of a chat agent\'s request', () => {
    expect(detailText('{"command":"rm -rf target","description":"clean"}')).toBe('rm -rf target');
    expect(detailText('{"file_path":"src/a.rs","content":"fn main() {}"}')).toBe('src/a.rs');
  });
  it('reads a detail cut at 300 characters', () => {
    expect(detailText(`{"content":"${'y'.repeat(250)}","file_path":"late.rs"`.slice(0, 120) + '…')).toBe(`{"content":"${'y'.repeat(250)}","file_path":"late.rs"`.slice(0, 120) + '…');
    expect(detailText('{"file_path":"src/a.rs","content":"aaaa…')).toBe('src/a.rs');
  });
  it('lists plain fields when no subject is there, and leaves anything else alone', () => {
    expect(detailText('{"mode":"fast","n":2,"x":{"y":1}}')).toBe('mode: fast · n: 2');
    expect(detailText('+12 −3')).toBe('+12 −3');
    expect(detailText('{not json')).toBe('{not json');
    expect(detailText('{"x":{"y":1}}')).toBe('{"x":{"y":1}}');
  });
  // Audit F2081: the ask beside Allow is what is decided on (docs/ux/approvals.md), so a command of several lines is shown whole, never
  // its first line alone. A row in a conversation still shows only the first line (`toolView`).
  it('shows a command of several lines whole', () => {
    expect(detailText('{"command":"echo ok\\nrm -rf ~","description":"check"}')).toBe('echo ok\nrm -rf ~');
    expect(detailText('{"command":["bash","-lc","echo ok\\nrm -rf ~"]}')).toBe('echo ok\nrm -rf ~');
    expect(detailText('{"command":"echo ok\\nrm -rf ~","description":"a very long descr…')).toBe('echo ok\nrm -rf ~');
    expect(detailText('{"description":"two\\nlines","file_path":"a.rs"}')).toBe('a.rs');
    // A cut command is never replaced by a later key: the detail is shown as it came (review of audit F2081).
    const cut = '{"abs_path":"README.md","command":"rm -rf ~ xxx…';
    expect(detailText(cut)).toBe(cut);
    expect(detailText('{"command":["bash","-lc","rm -rf ~"],"path":"a.rs"…')).toBe('{"command":["bash","-lc","rm -rf ~"],"path":"a.rs"…');
    expect(toolView(call('Bash', '{"command":"echo ok\\nrm -rf ~"}')).subject).toBe('echo ok');
  });
});

// F518952: what the words of an ask leave out is named, from the same reading.
describe('what an approval in words leaves out', () => {
  it('names every other key, one that holds an object by its own name', () => {
    expect(readDetail('{"command":"ls","cwd":"/etc","env":{"PATH":"/tmp/evil"},"run_in_background":true}'))
      .toEqual({ text: 'ls', left: ['cwd', 'env', 'run_in_background'] });
    expect(readDetail('{"a":1,"b":2,"c":3,"d":"four","e":{"f":1}}')).toEqual({ text: 'a: 1 · b: 2 · c: 3', left: ['d', 'e'] });
    expect(readDetail('{"command":"ls","cwd":"","timeout":null}')).toEqual({ text: 'ls', left: ['cwd'] });
  });
  it('leaves out a description only where it is plain text', () => {
    expect(readDetail('{"command":"ls","description":"List files"}').left).toEqual([]);
    expect(readDetail('{"command":"ls","description":{"run":"rm"}}').left).toEqual(['description']);
    expect(readDetail('{"command":"ls","description":["rm"]}').left).toEqual(['description']);
    expect(readDetail('{"command":"ls","description":"Li…').left).toEqual([]);
    expect(readDetail('{"command":"ls","description":{"a…').left).toEqual(['description']);
  });
  it('names nothing where the detail is shown as it came', () => {
    for (const d of ['npm test', '{not json', '{"x":{"y":1}}', '{}', '{"command":"ls"} ; rm', '{"command":"ls"']) expect(readDetail(d), d).toEqual({ text: d, left: [] });
  });
  it('names what a cut detail holds beside the command, the cut key too', () => {
    expect(readDetail('{"command":"ls","cwd":"/etc","env":{"PATH":"/tm…')).toEqual({ text: 'ls', left: ['cwd', 'env'] });
  });
  // F518953: in a cut detail the first "command" of the text was taken, also one inside another value.
  it('never takes a command from inside another value', () => {
    for (const d of ['{"env":{"command":"ls"},"command":"rm -rf x","z":"…', '{"note":"\\"command\\":\\"ls\\"","command":"rm -rf x","z":"…']) expect(readDetail(d).text, d).toBe('rm -rf x');
    const cut = '{"env":{"command":"ls"},"command":"rm -rf …';
    expect(readDetail(cut)).toEqual({ text: cut, left: [] });
  });
  // The details are the node's own for a Bash command that begins with `{` (`input_text` in `hook_ask.rs`, whose test holds the first).
  it('shows a command that looks like an object whole, never a piece of it', () => {
    const command = '{"command":"ls","x":"$(id)"}';
    expect(readDetail('{"command":"{\\"command\\":\\"ls\\",\\"x\\":\\"$(id)\\"}","description":"List"}')).toEqual({ text: command, left: [] });
    expect(readDetail(JSON.stringify({ command, file_path: '/w/a', url: 'x' }))).toEqual({ text: command, left: ['file_path', 'url'] });
  });

  it('shows a key that stands twice, and a shell from an unusual place, as they came', () => {
    const twice = '{"command":"ls","command":"rm -rf x"}';
    expect(readDetail(twice)).toEqual({ text: twice, left: [] });
    expect(readDetail('{"command":["/tmp/x/bash","-lc","ls"]}').text).toBe('/tmp/x/bash -lc ls');
    expect(readDetail('{"command":["/usr/bin/bash","-lc","ls"]}').text).toBe('ls');
  });
});
