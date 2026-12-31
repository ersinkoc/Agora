import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { leftOut, withoutBranches } from './shaderSwitches';
import { lightShader, lightShaders } from './shaderText';

const three = readFileSync(new URL('./node_modules/three/build/three.module.js', import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const texts = (code: string) => [...code.matchAll(/^(?:var|const) ([\w$]+) = ("(?:[^"\\]|\\[nt])*\\n(?:[^"\\]|\\[nt])*");$/gm)].map((m) => ({ name: m[1]!, text: JSON.parse(m[2]!) as string }));

/** What a driver reads: each line that starts with # whole, and the words, numbers and signs of the rest, the longest sign first. */
const read = (text: string) => text.split('\n').flatMap((line) => (line.trim().startsWith('#') ? [line.trim(), '\n']
  : line.match(/[A-Za-z_]\w*|(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?[uUfF]?|<<=|>>=|\+\+|--|<<|>>|<=|>=|==|!=|&&|\|\||\^\^|[-+*/%&|^]=|\S/g) ?? []));

describe("the 3D library's shader texts in the build", () => {
  it('say the same in the same order, in fewer characters', () => {
    const before = texts(three), gone = leftOut(three), out = lightShaders(three);
    expect(before.length).toBeGreaterThan(140);
    for (const { name, text } of before) {
      const built = new RegExp(`^(?:var|const) ${name.replace(/\$/g, '\\$')} = (".*");$`, 'm').exec(out)![1]!;
      expect(read(JSON.parse(built) as string), name).toEqual(gone.has(name) ? [] : read(withoutBranches(text)));
    }
    expect(out.length).toBeLessThan(three.length - 60_000);
  });

  it('change nothing else in the library', () => {
    const rest = (code: string) => code.replace(/^((?:var|const) [\w$]+ = )".*";$/gm, '$1');
    expect(rest(lightShaders(three))).toBe(rest(three));
  });

  it('keep the space that parts two words or two signs', () => {
    expect(lightShader('\tfloat a = b - -c + + d;\n\n\t#define X( y ) ( y * 2.0 )\n\treturn a / b;')).toBe('float a=b- -c+ +d;\n#define X( y ) ( y * 2.0 )\nreturn a/b;');
  });

  it('stop the build when a new three keeps its shaders another way', () => {
    expect(() => lightShaders('export const REVISION = "999";')).toThrow(/look at the new three/);
  });
});
