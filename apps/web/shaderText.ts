// three carries its shaders as text, with the indents and the spaces of their source. In the build they are left out (t-17982): the
// graphics driver reads the same words and signs in the same order, and the lines that start with # stay whole.
import { leftOut, withoutBranches } from './shaderSwitches';

const TEXT = /^((?:var|const) ([\w$]+) = )("(?:[^"\\]|\\[nt])*\\n(?:[^"\\]|\\[nt])*")(;)$/gm;
const SIGN = /[-+*/%<>=!&|^]/;
const WORD = /[\w.#]/;

/** One shader without the spaces that part nothing: not two words, nor two signs that would read as one. */
export function lightShader(text: string): string {
  return text.split('\n').map((line) => {
    const plain = line.trim();
    if (plain.startsWith('#') || plain.includes('//') || plain.includes('/*') || plain.includes('*/')) return plain;
    return plain.replace(/[ \t]+/g, (_, at: number) => {
      const before = plain[at - 1]!, after = plain[at + _.length]!;
      return (WORD.test(before) && WORD.test(after)) || (SIGN.test(before) && SIGN.test(after)) ? ' ' : '';
    });
  }).filter((line, i) => line !== '' || i === 0).join('\n');
}

/** three's module with every shader of its own written so. Throws when it no longer keeps them as this reads them. */
export function lightShaders(code: string): string {
  let count = 0;
  const gone = leftOut(code);
  const out = code.replace(TEXT, (_, before: string, name: string, text: string, after: string) => {
    count++;
    return before + JSON.stringify(gone.has(name) ? '' : lightShader(withoutBranches(JSON.parse(text) as string))) + after;
  });
  if (count < 100) throw new Error(`light-shaders: found ${count} shader texts in three; look at the new three`);
  return out;
}
