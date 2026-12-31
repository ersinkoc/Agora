import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

// The build leaves the shader text of every other material and feature out (apps/web/shaderSwitches.ts, t-17982). Something new that needs
// one of them would be drawn wrongly, or not at all, in the built app only: take its switch or program off those lists, then add it here.
const MATERIALS = ['MeshBasicMaterial', 'MeshLambertMaterial', 'MeshStandardMaterial'];
const ADDONS = ['controls/OrbitControls.js', 'environments/RoomEnvironment.js', 'geometries/RoundedBoxGeometry.js'];
const OBJECTS = /new (?:\w+\.)?(?:Points|Line|LineSegments|LineLoop|Sprite|SkinnedMesh|BatchedMesh|Fog|FogExp2|VideoTexture)\b/;
// A setting written out (`map: x`, `.map = x`, `setMorphAt(`) or short (`{ map, side }`).
const SETTINGS = /\b(?:clearcoat|sheen|iridescence|transmission|thickness|anisotropyMap|dispersion|specular|retroreflectivity|diffuseRoughness|bumpMap|normalMap|displacementMap|roughnessMap|metalnessMap|aoMap|lightMap|emissiveMap|alphaMap|specularMap|gradientMap|alphaHash|dithering|morphTargets|morphAttributes|setMorphAt|logarithmicDepthBuffer|reversedDepthBuffer|overrideMaterial|onBeforeCompile)\w*\s*[:=(,}]/;

/** What a file asks of three that the build has no shader text for. */
function asks(code: string): string[] {
  const words = code.replace(/\/\*[\s\S]*?\*\/|(^|\s)\/\/.*$/gm, '$1');
  return [
    ...[...words.matchAll(/new (?:\w+\.)?(\w*Material)\b/g)].map((m) => m[1]!).filter((name) => !MATERIALS.includes(name)),
    ...[...words.matchAll(/['"]three\/addons\/([^'"]+)['"]/g)].map((m) => m[1]!).filter((name) => !ADDONS.includes(name)),
    ...[OBJECTS, SETTINGS].flatMap((rule) => rule.exec(words)?.[0] ?? []),
  ];
}

const src = new URL('../', import.meta.url);
const files = (readdirSync(src, { recursive: true }) as string[]).map((f) => f.replace(/\\/g, '/')).filter((f) => /\.[jt]sx?$/.test(f) && !f.includes('.test.') && !f.startsWith('gen/'))
  .map((f) => ({ name: f, code: readFileSync(new URL(f, src), 'utf8') })).filter(({ code }) => /['"]three(?:\/[^'"]*)?['"]/.test(code));
const addons = ADDONS.map((f) => ({ name: f, code: readFileSync(new URL(`../../node_modules/three/examples/jsm/${f}`, import.meta.url), 'utf8') }));

describe('what the app draws with three', () => {
  it('has its shader text in the build, in every file that uses three', () => {
    expect(files.map((f) => f.name)).toEqual(expect.arrayContaining(['office/scene.ts', 'office/scenery.ts', 'office/avatar.ts']));
    for (const { name, code } of [...files, ...addons]) expect(asks(code), name).toEqual([]);
  });

  it('is refused when it is a new material, object, addon or setting, however it is written', () => {
    expect(asks('const m = new MeshToonMaterial({ color });')).toEqual(['MeshToonMaterial']);
    expect(asks('const m = new THREE.MeshPhysicalMaterial();')).toEqual(['MeshPhysicalMaterial']);
    expect(asks('new MeshStandardMaterial({ map, alphaMap })')).toEqual(['alphaMap }']);
    expect(asks('new MeshStandardMaterial({ normalMap, map })')).toEqual(['normalMap,']);
    expect(asks('material.bumpMap = picture;')).toEqual(['bumpMap =']);
    expect(asks('scene.fog = new Fog(0xffffff, 1, 9);')).toEqual(['new Fog']);
    expect(asks("import { Water } from 'three/addons/objects/Water.js';")).toEqual(['objects/Water.js']);
    expect(asks('// a normalMap, once\nnew MeshBasicMaterial({ map });')).toEqual([]);
  });
});
