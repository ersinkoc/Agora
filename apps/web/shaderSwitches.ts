// The Office draws with three of three's materials (Basic, Standard and, in the light of its room, Lambert), and three carries the shader
// text of every material and every feature. The build leaves out what stands behind a switch the Office never turns on, and the programs
// of the materials it does not have (t-17982). `src/office/shaderSwitches.test.ts` holds the Office to these lists.

/** The switches (`#define`) that no material, light or object of the Office turns on. */
export const OFF: ReadonlySet<string> = new Set([
  // MeshPhysicalMaterial
  'PHYSICAL', 'IOR', 'USE_SPECULAR', 'USE_CLEARCOAT', 'USE_CLEARCOATMAP', 'USE_CLEARCOAT_NORMALMAP', 'USE_CLEARCOAT_ROUGHNESSMAP', 'USE_IRIDESCENCE',
  'USE_IRIDESCENCEMAP', 'USE_IRIDESCENCE_THICKNESSMAP', 'USE_SHEEN', 'USE_SHEEN_COLORMAP', 'USE_SHEEN_ROUGHNESSMAP', 'USE_TRANSMISSION', 'USE_TRANSMISSIONMAP',
  'USE_THICKNESSMAP', 'USE_ANISOTROPY', 'USE_ANISOTROPYMAP', 'USE_DISPERSION', 'USE_SPECULAR_COLORMAP', 'USE_SPECULAR_INTENSITYMAP', 'USE_RETROREFLECTION',
  'USE_DIFFUSE_ROUGHNESS', 'USE_DIFFUSE_ROUGHNESSMAP',
  // bones, shapes that change into another, several shapes in one
  'USE_SKINNING', 'USE_MORPHTARGETS', 'USE_INSTANCING_MORPH', 'USE_BATCHING', 'USE_BATCHING_COLOR',
  // pictures on a surface other than its colour, and fog
  'USE_DISPLACEMENTMAP', 'USE_BUMPMAP', 'USE_LIGHTMAP', 'USE_AOMAP', 'USE_EMISSIVEMAP', 'USE_SPECULARMAP', 'USE_GRADIENTMAP', 'USE_ALPHAMAP', 'USE_ALPHAHASH',
  'USE_NORMALMAP', 'USE_NORMALMAP_TANGENTSPACE', 'USE_NORMALMAP_OBJECTSPACE', 'USE_PACKED_NORMALMAP', 'USE_ROUGHNESSMAP', 'USE_METALNESSMAP', 'USE_POINTS_UV',
  'USE_FOG', 'USE_LOGARITHMIC_DEPTH_BUFFER', 'USE_REVERSED_DEPTH_BUFFER', 'DECODE_VIDEO_TEXTURE', 'DECODE_VIDEO_TEXTURE_EMISSIVE', 'DITHERING',
]);

/** The programs of materials the Office does not have, by the name three's `ShaderChunk` gives them. */
export const PROGRAMS_LEFT_OUT = ['linedashed', 'meshmatcap', 'meshnormal', 'meshphong', 'meshtoon', 'points', 'shadow', 'sprite'] as const;

/** The pieces of shader that only those programs include. */
export const PIECES_LEFT_OUT = [
  'gradientmap_pars_fragment', 'lights_toon_fragment', 'lights_toon_pars_fragment', 'lights_phong_fragment', 'lights_phong_pars_fragment',
  'map_particle_fragment', 'map_particle_pars_fragment', 'shadowmask_pars_fragment',
] as const;

/** The lines of the `#if`s that go on with an `#elif`. */
function withElif(lines: readonly string[]): Set<number> {
  const open: number[] = [], out = new Set<number>();
  for (const [i, line] of lines.entries()) {
    if (/^\s*#\s*(ifdef|ifndef|if)\b/.test(line)) open.push(i);
    else if (/^\s*#\s*elif\b/.test(line)) out.add(open.at(-1) ?? -1);
    else if (/^\s*#\s*endif\b/.test(line)) open.pop();
  }
  return out;
}

/** One shader without the branches behind the switches in `off`. A condition of several parts, or with an `#elif`, stays as it is. */
export function withoutBranches(text: string, off: ReadonlySet<string> = OFF): string {
  const open: { cut: boolean; keep: boolean }[] = [];
  const out: string[] = [];
  const lines = text.split('\n'), chains = withElif(lines);
  for (const [i, line] of lines.entries()) {
    const plain = line.trim();
    const dead = open.some((b) => !b.keep);
    const start = /^#\s*(ifdef|ifndef|if)\b\s*(.*)$/.exec(plain);
    if (start) {
      const name = start[1] === 'if' ? /^defined\s*\(\s*(\w+)\s*\)$/.exec(start[2]!)?.[1] : start[2]!.trim();
      const cut = name !== undefined && off.has(name) && !chains.has(i);
      open.push({ cut, keep: !cut || start[1] === 'ifndef' });
      if (cut) continue;
    } else if (/^#\s*(else|elif|endif)\b/.test(plain)) {
      const last = open.at(-1);
      if (!last) throw new Error(`shader-switches: ${plain} without its #if`);
      if (/^#\s*endif/.test(plain)) open.pop();
      if (last.cut) {
        if (/^#\s*else/.test(plain)) last.keep = !last.keep;
        continue;
      }
    }
    if (!dead) out.push(line);
  }
  if (open.length) throw new Error('shader-switches: an #if without its #endif');
  return out.join('\n');
}

/** The variables of three's module that hold the programs and pieces to leave out, read from its `ShaderChunk`. */
export function leftOut(code: string): Set<string> {
  const names = [...PROGRAMS_LEFT_OUT.flatMap((p) => [`${p}_vert`, `${p}_frag`]), ...PIECES_LEFT_OUT];
  return new Set(names.map((name) => {
    const found = new RegExp(`^\\t${name}: ([\\w$]+),?$`, 'm').exec(code)?.[1];
    if (!found) throw new Error(`shader-switches: three has no ${name}; look at the new three`);
    return found;
  }));
}
