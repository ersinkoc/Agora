import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { pageScriptText } from '../pageScript';

it.each(['src/entryCheck.js', 'src/themes/themeFirst.js'])('%s: the built text is shorter, a script of its own and in no newer form than its file', (file) => {
  const source = readFileSync(file, 'utf8');
  const text = pageScriptText(file, source);
  expect(text.length).toBeLessThan(source.length / 2);
  expect(text).not.toMatch(/\/\/ |\/\*/);
  // Of what came after the files' own forms: arrow functions, `catch` without a name, `?.`, `??`, `**`, spread, async.
  expect(text).not.toMatch(/=>|catch\{|\?\.|\?\?|\*\*|\.\.\.|\basync\b|\b(?:import|export|let|const|class)\b/);
  // One function that calls itself: no name of it stands on the page.
  expect(text).toMatch(/^\(function\(\)\{[\s\S]*\}\)\(\);?$/);
  expect(() => new Function(text)).not.toThrow();
});

it('stops the build at a file that is no script', () => {
  expect(() => pageScriptText('a.js', 'function (')).toThrow('a.js');
  expect(() => pageScriptText('a.js', '// nothing but words')).toThrow('a.js');
});
