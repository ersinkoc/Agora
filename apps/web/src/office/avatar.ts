import { Group, Mesh, MeshBasicMaterial, TorusGeometry } from 'three';
import { campusMark } from './crowdDots';
import { avatarMotion } from './avatarMotion';
import type { OfficeAgent } from './model';
import type { Blocks, Palette } from './scenery';

type Part = Parameters<Blocks['figure']>[0][number];
type Profile = 'visor' | 'pilot' | 'survey' | 'orb' | 'console';

// Shared static geometries for the dual-ring beacon, so a rebuild makes no new geometry; each avatar owns only its material.
const HALO_GEOMETRY = new TorusGeometry(0.34, 0.045, 8, 32);
const OUTER_HALO_GEOMETRY = new TorusGeometry(0.49, 0.025, 8, 36);

/** Related manifest kinds share a silhouette. Additional kinds get a stable profile. */
function profileFor(kind: string | undefined): Profile {
  const family = kind?.replace(/-acp$/, '');
  switch (family) {
    case 'codex': return 'visor';
    case 'claude-code': return 'pilot';
    case 'wrongstack': return 'survey';
    case 'antigravity': return 'orb';
    case 'opencode':
    case 'shell':
    case undefined: return 'console';
    default: {
      const profiles: readonly Profile[] = ['visor', 'pilot', 'survey', 'orb', 'console'];
      let hash = 0;
      for (const glyph of family) hash = (Math.imul(hash, 31) + glyph.codePointAt(0)!) >>> 0;
      return profiles[hash % profiles.length]!;
    }
  }
}

/** A figure's colours: its suit, its shell (head and trim) and its state mark. The campus crowd (crowdDots.ts) uses the same ones. */
export function figureColours(p: Palette, agent: OfficeAgent, index: number, online: boolean) {
  const status = online ? p.states[agent.state] : p.states.idle;
  const suit = online ? p.suit[index % p.suit.length]!.clone().lerp(p.stone, 0.21) : p.muted;
  const shell = p.porcelain.clone().lerp(suit, 0.40);
  return { suit, shell, status };
}

export function avatar(b: Blocks, p: Palette, agent: OfficeAgent, index: number, online: boolean, detail = true) {
  const human = new Group();
  const { suit, shell, status } = figureColours(p, agent, index, online);
  const joint = p.back.clone().lerp(p.muted, 0.43);
  const face = p.back.clone().lerp(p.line, 0.24);
  const lens = online ? p.litGlass : p.stone;
  const profile = profileFor(agent.kind);
  const width = profile === 'console' ? 0.60 : profile === 'survey' ? 0.42 : 0.50;
  const body: Part[] = [
    [0, 0.66, 0, width, 0.47, 0.33, suit],
    [0, 0.73, -0.162, width * 0.66, 0.19, 0.05, shell],
    [0, 0.64, 0.176, 0.28, 0.31, 0.11, joint],
    [0, 0.89, 0, 0.19, 0.18, 0.18, joint],
  ];
  const shoulder = width / 2 + 0.06;
  const limbs: Part[] = [];
  for (const side of [-1, 1]) {
    const shoulderX = side * shoulder;
    body.push([shoulderX, 0.78, 0.008, 0.16, 0.15, 0.19, shell]);
    limbs.push(
      [shoulderX, 0.59, -0.029, 0.13, 0.25, 0.16, suit],
      [shoulderX, 0.459, -0.07, 0.103, 0.10, 0.13, shell],
      [side * 0.132, 0.32, 0.018, 0.16, 0.26, 0.17, joint],
      [side * 0.132, 0.16, -0.055, 0.195, 0.12, 0.28, suit],
    );
  }
  switch (profile) {
    case 'visor':
      body.push([0, 1.095, 0, 0.51, 0.36, 0.38, shell],
        [0, 1.10, -0.19, 0.45, 0.134, 0.056, face],
        [0, 1.10, -0.222, 0.34, 0.038, 0.021, lens]);
      break;
    case 'pilot':
      human.add(b.figure([[0, 1.095, 0, 0.45, 0.46, 0.43, shell]], false, 'sphere'));
      body.push([0, 1.078, -0.188, 0.30, 0.16, 0.10, face],
        [0, 1.09, -0.244, 0.15, 0.045, 0.028, lens],
        [-0.245, 1.12, 0.002, 0.13, 0.21, 0.22, suit],
        [0.245, 1.12, 0.002, 0.13, 0.21, 0.22, suit]);
      break;
    case 'survey':
      body.push([0, 1.065, 0, 0.34, 0.32, 0.37, shell],
        [0, 1.075, -0.202, 0.24, 0.18, 0.080, face],
        [0, 1.075, -0.25, 0.083, 0.084, 0.03, lens],
        [-0.09, 1.30, 0.047, 0.05, 0.22, 0.05, joint],
        [-0.09, 1.425, 0.047, 0.092, 0.078, 0.092, suit]);
      break;
    case 'orb':
      human.add(b.figure([[0, 1.125, 0, 0.39, 0.43, 0.39, shell]], false, 'sphere'));
      body.push([0, 1.16, 0, 0.65, 0.078, 0.42, suit],
        [0, 1.123, -0.176, 0.25, 0.18, 0.073, face],
        [0, 1.123, -0.215, 0.075, 0.091, 0.025, lens]);
      break;
    case 'console':
      body.push([0, 1.075, 0, 0.45, 0.39, 0.41, suit],
        [0, 1.085, -0.205, 0.37, 0.27, 0.065, face],
        [-0.083, 1.115, -0.24, 0.069, 0.046, 0.023, lens],
        [0.075, 1.115, -0.24, 0.069, 0.046, 0.023, lens],
        [0, 1.036, -0.24, 0.13, 0.023, 0.022, lens]);
      break;
  }
  const firstLimb = body.length;
  body.push(...limbs);
  const chassis = b.figure(body, false, detail ? 'bevel' : 'box');
  human.add(chassis);
  const cadence = { visor: 13, pilot: 9, survey: 10.5, orb: 7.5, console: 12 }[profile];
  const pose = online ? avatarMotion(chassis, firstLimb, limbs, shoulder, cadence) : undefined;
  // Both marks are made, one shown: "needs you" (an exclamation) or the plain state block. A change of state shows the other and
  // paints it, with no rebuild.
  const marker = new Group();
  const alert = b.figure([[0, 1.76, 0, 0.085, 0.23, 0.085, status], [0, 1.56, 0, 0.084, 0.075, 0.084, status]], online);
  // A small light off to one side keeps the monitor visible at desk scale.
  const plain = detail
    ? b.figure([[0.26, 1.52, 0, 0.10, 0.10, 0.10, status]], online, 'sphere')
    : b.figure([[0, 1.53, 0, 0.21, 0.11, 0.21, status]], online);
  marker.add(alert, plain);
  // The halo is the one thing on the floor that says "needs you" from farther away than the exclamation above the head: an amber ring
  // that follows the figure, visible only in that state and painted with the state colour (in place, like the desk and the mark).
  const haloMaterial = new MeshBasicMaterial({ color: status, transparent: true, opacity: 0.92, depthWrite: false, toneMapped: false });
  const outerHaloMaterial = new MeshBasicMaterial({ color: status, transparent: true, opacity: 0.45, depthWrite: false, toneMapped: false });
  const halo = new Mesh(HALO_GEOMETRY, haloMaterial);
  const outerHalo = new Mesh(OUTER_HALO_GEOMETRY, outerHaloMaterial);
  halo.add(outerHalo);
  halo.rotation.x = Math.PI / 2;
  halo.position.y = 1.62;
  halo.visible = false;
  human.add(halo);
  const paint = (state: OfficeAgent['state']) => {
    const needs = state === 'needs-you' && online;
    alert.visible = needs;
    plain.visible = !needs;
    halo.visible = needs;
    if (!online) return;
    if (!detail) {
      plain.setMatrixAt(0, campusMark(state === 'working'));
      plain.instanceMatrix.needsUpdate = true;
      plain.boundingSphere = null;
    }
    const now = p.states[state];
    if (needs) {
      haloMaterial.color.copy(now);
      outerHaloMaterial.color.copy(now);
    }
    for (const [mesh, count] of [[alert, 2], [plain, 1]] as const) {
      for (let i = 0; i < count; i++) mesh.setColorAt(i, now);
      if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
    }
  };
  paint(agent.state);
  human.add(marker);
  const boot = limbs[3]!;
  return { human, marker, stateMark: plain, halo, paint, pose, restSole: boot[1] - boot[4] / 2, dispose: () => { haloMaterial.dispose(); outerHaloMaterial.dispose(); } };
}
