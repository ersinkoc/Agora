// Every class of three can write itself as JSON and many can read it back (`toJSON`, `fromJSON`), for its editor and its file format. The
// Office builds its scene from code and never does either, so the build leaves these methods out (t-17982).
// `src/office/threeJson.test.ts` holds the Office to that.

const METHOD = /^\t(?:static )?(?:toJSON|fromJSON)\([^\n]*\{\n(?:(?:\t\t[^\n]*)?\n)*?\t\}\n/gm;

/** three's core without its `toJSON` and `fromJSON` methods. Throws when it no longer writes them as this reads them. */
export function withoutJson(code: string): string {
  let count = 0;
  const out = code.replace(/\r\n/g, '\n').replace(METHOD, () => { count++; return ''; });
  if (count < 60 || /^\s+(?:static )?(?:toJSON|fromJSON)\s*\([^;\n]*\{/m.test(out)) throw new Error(`three-json: took ${count} methods out and could not read them all; look at the new three`);
  return out;
}
