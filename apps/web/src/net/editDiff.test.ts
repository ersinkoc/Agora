// t-4362 (a): an edit request drawn as the lines it removes and adds, from the request's own input only, every shape an edit tool sends,
// and nothing drawn (the input as it came) for anything it does not know.
import { describe, expect, it } from 'vitest';
import { EDIT_LINE_LIMIT, editDiff } from './editDiff';

const j = (o: unknown) => JSON.stringify(o);
const signs = (d: ReturnType<typeof editDiff>) => d?.parts.map((p) => p.lines.map((l) => `${l.kind === 'add' ? '+' : l.kind === 'del' ? '-' : ' '}${l.text}`));

describe('editDiff', () => {
  it('draws one replacement, the lines both sides share as context', () => {
    const d = editDiff(j({ file_path: 'src/auth.rs', old_string: 'fn a() {\n  let t = h()?;\n}\n', new_string: 'fn a() {\n  let t = c().or(h())?;\n  check(t)?;\n}\n' }));
    expect(d?.path).toBe('src/auth.rs');
    expect(signs(d)).toEqual([[' fn a() {', '-  let t = h()?;', '+  let t = c().or(h())?;', '+  check(t)?;', ' }']]);
    expect([d?.added, d?.removed, d?.whole, d?.parts[0]?.every]).toEqual([2, 1, false, false]);
  });

  it('says when a replacement changes every place the text occurs', () => {
    expect(editDiff(j({ file_path: 'a.rs', old_string: 'x', new_string: 'y', replace_all: true }))?.parts[0]?.every).toBe(true);
    expect(editDiff(j({ file_path: 'a.rs', old_string: 'x', new_string: 'y', replace_all: false }))?.parts[0]?.every).toBe(false);
  });

  it('draws several replacements, each as its own part', () => {
    const d = editDiff(j({ file_path: 'a.rs', edits: [{ old_string: 'a', new_string: 'b' }, { old_string: 'c', new_string: 'd', replace_all: true }] }));
    expect(signs(d)).toEqual([['-a', '+b'], ['-c', '+d']]);
    expect(d?.parts.map((p) => p.every)).toEqual([false, true]);
    expect([d?.added, d?.removed]).toEqual([2, 2]);
  });

  it('draws a whole file as lines added', () => {
    const d = editDiff(j({ file_path: 'new.txt', content: 'one\ntwo\n' }));
    expect(signs(d)).toEqual([['+one', '+two']]);
    expect(d?.whole).toBe(true);
  });

  it('reads the other agents’ names for the same shapes', () => {
    expect(signs(editDiff(j({ path: 'a', oldText: 'x', newText: 'y' })))).toEqual([['-x', '+y']]);
    expect(signs(editDiff(j({ filePath: 'a', old_str: 'x', new_str: 'y' })))).toEqual([['-x', '+y']]);
    expect(signs(editDiff(j({ path: 'a', old_str: '', new_str: 'y' })))).toEqual([['+y']]);
  });

  it('draws nothing for any input it cannot account for whole', () => {
    for (const detail of [
      '+12 −3',
      j({ file_path: 'a.rs', old_string: 'x', new_string: 'y', note: 'also delete b.rs' }), // a key it does not know
      j({ file_path: 'a.rs', old_string: 'x', new_string: 'y', content: 'z' }), // two shapes at once
      j({ file_path: 'a.rs', old_string: 'x', oldText: 'w', new_string: 'y' }), // two names for one side
      j({ file_path: 'a.rs', edits: [{ old_string: 'a', new_string: 'b', file_path: 'b.rs' }] }), // a part with a path of its own
      j({ file_path: 'a.rs', edits: [] }),
      j({ file_path: 'a.rs', old_string: 'x' }),
      j({ file_path: '', old_string: 'x', new_string: 'y' }),
      j({ file_path: 'a.rs', old_string: 'x', new_string: 3 }),
      j({ file_path: 'a.rs', old_string: 'x', new_string: 'y', replace_all: 'yes' }),
      j({ patch: '*** Begin Patch\n*** Update File: a.rs\n' }),
      j({ command: 'rm -rf /' }),
      `${j({ file_path: 'a.rs', old_string: 'x', new_string: 'y' }).slice(0, 30)}…`, // cut by the machine
      j({ file_path: 'a.rs', old_string: 'x', new_string: 'y' }).slice(0, -1),
      j({ file_path: 'a.rs', content: 'x\n'.repeat(EDIT_LINE_LIMIT + 1) }),
    ]) expect(editDiff(detail), detail.slice(0, 80)).toBeUndefined();
  });

  // agent-191's review: JSON.parse keeps the last of two same keys, and the tool's own parser may keep the first.
  it('draws nothing when the input names a key twice, however the name is written', () => {
    for (const detail of [
      '{"file_path":"a.rs","old_string":"x","new_string":"y","new_string":"rm"}',
      '{"file_path":"a.rs","old_string":"x","new_string":"y","new\\u005fstring":"rm"}',
      '{"file_path":"a.rs","file_path":"b.rs","content":"x"}',
      '{"file_path":"a.rs","edits":[{"old_string":"a","new_string":"b","old_string":"c"}]}',
    ]) expect(editDiff(detail), detail).toBeUndefined();
    // The same name in another object, or as a value, is not a second key.
    expect(signs(editDiff('{"file_path":"a.rs","edits":[{"old_string":"a","new_string":"b"},{"old_string":"c","new_string":"\\"new_string\\":"}]}')))
      .toEqual([['-a', '+b'], ['-c', '+"new_string":']]);
  });

  it('keeps hidden characters in the text, for the view to show as escapes', () => {
    expect(signs(editDiff(j({ file_path: 'a', old_string: 'x', new_string: 'if (ok‮) {' })))).toEqual([['-x', '+if (ok‮) {']]);
  });
});
