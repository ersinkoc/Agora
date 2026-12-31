import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { leftOut, OFF, PIECES_LEFT_OUT, withoutBranches } from './shaderSwitches';
import { lightShaders } from './shaderText';

const three = readFileSync(new URL('./node_modules/three/build/three.module.js', import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const texts = [...three.matchAll(/^(?:var|const) ([\w$]+) = ("(?:[^"\\]|\\[nt])*\\n(?:[^"\\]|\\[nt])*");$/gm)].map((m) => ({ name: m[1]!, text: JSON.parse(m[2]!) as string }));

/** What is left of a shader once the driver has read its conditions, with these switches on and every number they compare as given. */
function read(text: string, on: ReadonlySet<string>, number: number): string[] {
  const holds = (condition: string) => {
    const words = condition.replace(/defined\s*\(?\s*(\w+)\s*\)?/g, (_, name: string) => (on.has(name) ? '1' : '0')).replace(/[A-Za-z_]\w*/g, String(number));
    if (!/^[\d\s.()<>=!&|+*-]*$/.test(words)) throw new Error(`cannot read ${condition}`);
    return Boolean(new Function(`return (${words});`)());
  };
  const open: { live: boolean; done: boolean }[] = [];
  const out: string[] = [];
  for (const line of text.split('\n').map((l) => l.trim())) {
    const m = /^#\s*(ifdef|ifndef|if|elif|else|endif)\b\s*(.*)$/.exec(line);
    if (!m) { if (line && open.every((b) => b.live)) out.push(line); continue; }
    const [, word, rest] = m as unknown as [string, string, string];
    const last = open.at(-1);
    if (word === 'endif') open.pop();
    else if (word === 'else') { last!.live = !last!.done; last!.done = true; }
    else if (word === 'elif') { last!.live = !last!.done && holds(rest); last!.done ||= last!.live; }
    else { const live = word === 'ifdef' ? on.has(rest) : word === 'ifndef' ? !on.has(rest) : holds(rest); open.push({ live, done: live }); }
  }
  return out;
}

describe('the shader branches the Office never turns on', () => {
  it('are left out, and every shader reads the same with any other switches on', () => {
    const names = [...new Set(texts.flatMap(({ text }) => [...text.matchAll(/^\s*#\s*(?:if|ifdef|ifndef|elif)\b(.*)$/gm)].flatMap((m) => m[1]!.match(/[A-Za-z_]\w*/g) ?? [])))].filter((n) => n !== 'defined' && !OFF.has(n));
    expect(names.length).toBeGreaterThan(40);
    let seed = 17982;
    const chance = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
    const sets = [new Set<string>(), new Set(names), ...Array.from({ length: 30 }, () => new Set(names.filter(() => chance() < 0.5)))];
    for (const { name, text } of texts) {
      const light = withoutBranches(text);
      for (const [i, on] of sets.entries()) expect(read(light, on, i % 3), `${name}, set ${i}`).toEqual(read(text, on, i % 3));
    }
    const size = (all: string[]) => all.reduce((n, t) => n + t.length, 0);
    expect(size(texts.map((t) => withoutBranches(t.text)))).toBeLessThan(size(texts.map((t) => t.text)) * 0.8);
  });

  it('are switches this three still has, so a renamed one is noticed', () => {
    for (const name of OFF) expect(new RegExp(`\\b${name}\\b`).test(three), name).toBe(true);
  });

  it('leave a condition of several parts and one with an #elif whole', () => {
    const several = '#if defined( USE_FOG ) || defined( USE_MAP )\na\n#endif', chain = '#ifdef USE_FOG\na\n#elif defined( USE_MAP )\nb\n#endif';
    expect(withoutBranches(several)).toBe(several);
    expect(withoutBranches(chain)).toBe(chain);
    expect(withoutBranches('#ifndef USE_FOG\na\n#else\nb\n#endif\nc')).toBe('a\nc');
    expect(() => withoutBranches('#ifdef USE_MAP\na')).toThrow(/without its #endif/);
  });

  it('leave every piece that a program or the code still includes', () => {
    const gone = leftOut(three);
    const names = new Map([...three.matchAll(/^\t(\w+): ([\w$]+),?$/gm)].map((m) => [m[2]!, m[1]!]));
    const left = texts.filter(({ name }) => !gone.has(name)).map(({ name, text }) => ({ name: names.get(name) ?? name, text: withoutBranches(text) }));
    const code = three.replace(/^(?:var|const) [\w$]+ = ".*";$/gm, '');
    const included = new Map([...left, { name: 'the code', text: code }].flatMap(({ name, text }) => [...text.matchAll(/#include +<(\w+)>/g)].map((m) => [m[1]!, name] as const)));
    expect(included.size).toBeGreaterThan(80);
    for (const piece of PIECES_LEFT_OUT) expect(included.get(piece), `${piece} is still included by`).toBeUndefined();
    // three also asks for pieces by name (`ShaderChunk[ 'x' ]`).
    for (const m of code.matchAll(/ShaderChunk(?:\.(\w+)|\[ '(\w+)' \])/g)) expect(PIECES_LEFT_OUT, m[0]).not.toContain(m[1] ?? m[2]);
  });

  it('leave the programs of the three materials it has', () => {
    const gone = leftOut(three);
    expect(gone.size).toBe(24);
    const light = lightShaders(three);
    for (const kept of ['meshbasic', 'meshphysical', 'meshlambert', 'depth', 'cube', 'background', 'backgroundCube', 'equirect']) for (const kind of ['vert', 'frag']) {
      const name = new RegExp(`^\\t${kept}_${kind}: ([\\w$]+),?$`, 'm').exec(three)![1]!;
      expect(light, `${kept}_${kind}`).toMatch(new RegExp(`^(?:var|const) ${name.replace(/\$/g, '\\$')} = ".*main\\(\\)`, 'm'));
    }
    expect(() => leftOut(three.replace('\tmeshtoon_vert: ', '\tmeshcartoon_vert: '))).toThrow(/no meshtoon_vert/);
  });
});
