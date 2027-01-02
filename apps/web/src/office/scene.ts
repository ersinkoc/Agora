import type { MachineColour } from '../net/machineColour';
import {
  ACESFilmicToneMapping, Box3, Color, CurvePath, DirectionalLight, Group, HemisphereLight, LineCurve3, Mesh, MeshBasicMaterial, PCFShadowMap, PerspectiveCamera, PMREMGenerator, QuadraticBezierCurve3, Raycaster, RepeatWrapping, Scene, SRGBColorSpace, TextureLoader, TubeGeometry, Vector2, Vector3, WebGLRenderer, type Curve,
} from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import type { OfficeActivity, OfficeAgent, OfficeBuilding, OfficeFloor, OfficeSelection } from './model';
import { onBreak, stalled, taskColumns } from './model';
import { releaseContext } from './releaseContext';
import { CAMPUS_DESKS, DESK_LIMIT, FLOOR_LIMIT, includePlaces, shownBuildings, shownDesks, shownFloors } from './directory';
import { buildingCore, courtyard, houseStyle, officeGarden, plaza, postalStation, repositoryBuilding } from './campus';
import { campusGrid, fitCampus, perimeterGardens, pavilionFront, PARK_D, PARK_W, POST_SETBACK } from './campusPlan';
import { WalkControls, type WalkInput } from './walk';
import { AGENT_RADIUS, BASE_FLOOR_Y, BOARD_STOP, DESK_MAT_TOP, FLOOR_D, FLOOR_W, deskPosition, floorObstacles } from './floorPlan';
import { CrowdBody, CrowdSurface, arrangeCrowd } from './crowd';
import {
  GARDEN_Y, aheadOnLoop, gardenLayout, gardenPosition, gardenRoutes, gardenSlot, gardenStop, inLift, moveInGarden,
  placeInGarden, placeOnBoardWalk, projectTrip, type GardenPosition, type GardenRoutes, type LiftUse,
} from './garden';
import { LiftCabin, LIFT_LANDING_TOP, liftRideHeight } from './lift';
import { RECALL_LIMIT, RecallTrail, type RecallCue } from './recall';
import { Blocks, LEVEL_H, capsule, desk, floorSignal, officeFloor, officePalette, paper, iguana, roomInterior, tube, type FloorPaint, type FloorSignal } from './scenery';
import { measureRoute, placeOnRoute } from './navigation';
import { CAT_RADIUS, catPath, catSeatAtDesk, catSeatNear, circuitDistanceNear, courtyardCatRoute, officeCat, officeCatRoute } from './cat';
import { avatar, figureColours } from './avatar';
import { CrowdDots, fullFigures, type DotColours } from './crowdDots';
import { roofBeacon } from './roofBeacon';
import { FloorPulse } from './floorPulse';
import { LABEL_GAP, meets, placeOffBody, type Rect } from './labelPlace';
import { WORK_LEAN, type AvatarPose } from './avatarMotion';
import { ContactShadows, contactSurfaces, type ContactSurfaces } from './contactShadows';
import { ShadowMarks } from './shadowPass';
import { keyZoom, zoomedDistance } from './cameraKeys';
import { benchAgents, benchLayout } from './bench';
import { timeOfDayRig, type TimeOfDayPreset, type TimeOfDayRig } from './timeOfDay';
import oakUrl from './assets/oak.webp';
import { onFontsLoaded } from '../design/fontsLoaded';
import { boardKey, officeKey } from './sceneKeys';

// t-4340: two tags of the floor never come closer than LABEL_GAP (px): stacked 2 px apart, an offline tag (it has no border) read as
// lying under the one above it. t-5495: meets and the campus's own placement live in labelPlace.ts.
// t-3145: room kept above the campus for a building's tag stack, in CSS px.
const CAMPUS_TAG_ROOM = 96;
// On a narrow stage the farthest building's tags are pushed up over the nearer ones' (placeLabels). Leave a gap below the title.
const CAMPUS_TAG_ROW = 60;
const MAX_FLIGHTS = 12;
/** t-6313 step 7: the share of a drag's leftover motion the camera takes each frame as it glides to a stop. */
const CAMERA_DAMPING = 0.12;
const FLIGHT_MS = 2200;
const BOARD_DWELL = 1.8;
const BOARD_SPEED = 2.75;
/** t-6313 step 11: how long a finishing agent's stretch lasts, and how far a stalled agent's head hangs (radians, toward the desk). */
const STRETCH_SECONDS = 1.6;
const STALL_LEAN = -0.28;

function gardenSeatIds(building: OfficeBuilding, visible: readonly OfficeAgent[]) {
  const ordinary = building.floors.slice(0, FLOOR_LIMIT).flatMap((floor) => floor.agents.slice(0, DESK_LIMIT).map((agent) => agent.id));
  const present = new Set(ordinary);
  const pinned = new Set(visible.map((agent) => agent.id));
  const extra = [...pinned].filter((id) => !present.has(id));
  return includePlaces([...ordinary, ...extra], FLOOR_LIMIT * DESK_LIMIT, (id) => pinned.has(id));
}

interface Figure {
  home: Vector3;
  board: Vector3;
  human: Group;
  marker: ReturnType<typeof avatar>['marker'];
  halo: ReturnType<typeof avatar>['halo'];
  dispose: ReturnType<typeof avatar>['dispose'];
  pose: ReturnType<typeof avatar>['pose'];
  restSole: number;
  stride: number;
  shadow?: { index: number; surface: ContactSurfaces };
  /** Its place in the campus crowd's batch (t-6313 step 8): its own meshes are hidden but for the needs-you marks. */
  dot?: number;
  /** Paints the desk and the mark for a state, in place: a change of state rebuilds nothing. */
  paint: (state: OfficeAgent['state']) => void;
  agent: OfficeAgent;
  /** t-6313 step 11: when its finishing stretch began (scene seconds), -1 until it is first drawn; undefined when there is none. */
  stretchAt?: number;
  /** Where the cat waits when this agent needs you (t-6313 step 5b): beside its desk on the floor shown, or on the forecourt. */
  catSeat?: { spot: Vector3; face: Vector3 };
  live: boolean;
  visitSeconds?: number;
  boardWalkSeconds: number;
  boardDistance: number;
  atBoard: boolean;
  resting: boolean;
  crowd: CrowdBody;
  floorSurface: CrowdSurface;
  gardenSurface: CrowdSurface;
  lift: LiftUse;
  gardenSlot: number;
  gardenSlots: number;
  labelHeight: number;
  gardens: GardenRoutes;
  trip: GardenPosition;
  seat: number;
  heading: number;
  pendingVisit?: { title?: string; queuedAt: number };
  task?: string;
}

interface SceneLift {
  use: LiftUse;
  cabin: LiftCabin;
  view: ReturnType<typeof officeGarden>;
  /** Its key among the shadow casters (ShadowMarks), made once. */
  shadowKey: string;
}

interface Flight {
  model: Group;
  path: Curve<Vector3>;
  kind: OfficeActivity['kind'];
  duration: number;
  start: number;
}

interface SceneTarget { location?: OfficeSelection; bounds: Box3; board?: string; walker?: Figure }
export type WalkTarget = { kind: 'board' } | { kind: 'agent'; id: string };

/** A resting trip placed at its garden spot stands there (t-6313 step 5): the spot is its stop. */
function settledTrip(trip: GardenPosition) {
  if (trip.commute > 0) trip.stop = trip.loop;
  return trip;
}

export class OfficeScene {
  private scene = new Scene();
  private ambient = new HemisphereLight(0xffffff, 0x9295af);
  private sun = new DirectionalLight(0xffffff);
  private fill = new DirectionalLight();
  private rim = new DirectionalLight();
  private envRT: ReturnType<PMREMGenerator['fromScene']> | null = null;
  private camera = new PerspectiveCamera(35, 1, 0.1, 750);
  private renderer: WebGLRenderer;
  private controls: OrbitControls;
  private model = new Group();
  private walkRoom = new Group();
  private oak;
  private blocks: Blocks;
  private palette: ReturnType<typeof officePalette>;
  private themeKey = '';
  private geometryKey = '';
  private layoutKey = '';
  private targets: SceneTarget[] = [];
  private walker: WalkControls;
  private aimed?: WalkTarget;
  private press?: { id: number; x: number; y: number };
  private rightPress?: { x: number; y: number };
  private ray = new Raycaster();
  private cursor = new Vector2();
  private route?: OfficeActivity;
  private tracer?: Mesh<TubeGeometry, MeshBasicMaterial>;
  private cameraKey = '';
  private center = new Vector3();
  private hub = new Vector3();
  private post = new Vector3();
  private repositoryDock = new Vector3();
  private repositoryNode?: string;
  private repositoryBoard?: string;
  private boardPorts = new Map<string, Vector3>();
  private repositoryVisible = false;
  private buildingPorts = new Map<string, Vector3>();
  private agentPorts = new Map<string, Vector3>();
  private frame = new Box3();
  private campusFrames: Box3[] = [];
  private atHome = true;
  private insets = { top: 0, bottom: 0, labelTop: 0 };
  private plan = false;
  private labels = new Map<string, Vector3>();
  // t-5495: each building's frame on the campus, by its tag's point: its tags are placed off the building's rect on the stage, never on it.
  private labelBodies = new Map<string, Box3>();
  private corner = new Vector3();
  // Each label's width and height once it was first shown (placeLabels), until the next rebuild or until what it says changes: a label
  // whose words follow the agents' states (its `data-sig`) is measured again when they change, which a repaint does not rebuild (t-635).
  private labelSizes = new WeakMap<HTMLElement, [number, number, string]>();
  // One path draws a hairline from every label the collision pass moved back to its desk (one attribute write a frame, only when it changes).
  private leaderPath?: SVGPathElement;
  private leaderD = '';
  private anchorPath?: SVGPathElement;
  private anchorD = '';
  private agentLabels = new Map<string, Vector3>();
  // t-2951: a resting agent's tag stays at its desk while the figure is away (the garden, the board): the tag's point, and where the
  // figure is (its head), so the leader joins the name to the body. Written in the frame's update, read by placeLabels.
  private labelFollowers = new Map<Vector3, Vector3>();
  private figures = new Map<string, Figure>();
  // Each drawn floor's light strips: the signal they show now and how to paint them again (a change of state rebuilds nothing, t-635).
  private floorStrips = new Map<string, { signal: FloorSignal; paint: FloorPaint }>();
  private floorPulse = new FloorPulse(() => this.invalidate());
  private colours: ReadonlyMap<string, MachineColour> = new Map();
  private buildingWindows = new Map<string, { beacon?: ReturnType<typeof roofBeacon>; paint: (activeFloors: readonly boolean[], glow: number) => void; active: boolean[] }>();
  private timeOfDay: TimeOfDayPreset = 'day';
  private shadowExtent = 12;
  private currentGlow = 0;
  private lightTween?: { from: TimeOfDayRig; to: TimeOfDayRig; start: number; duration: number };
  private cameraTween?: { fromTarget: Vector3; toTarget: Vector3; fromPos: Vector3; toPos: Vector3; start: number; duration: number };
  private cameraTweenReady = false;
  private recallTrail = new RecallTrail();
  private recallCues: RecallCue[] = [];
  private nextCues: RecallCue[] = [];
  private previousActorPosition = new Vector3();
  private before = new Vector3();
  private flights: Flight[] = [];
  private trafficModels: Record<OfficeActivity['kind'], Group[]> = { message: [], capsule: [], task: [] };
  private shadows?: ContactShadows;
  /** t-6313 step 8: a large campus's agents, one batch for all of them (crowdDots.ts). */
  private dots?: CrowdDots;
  /** t-6313 step 9: the agents past a floor's desks, standing at its hot-desk bench: one batch for every bench in view. */
  private bench?: CrowdDots;
  private benchSeats = new Map<string, { index: number; state: OfficeAgent['state']; colour: number }>();
  private cat?: ReturnType<typeof officeCat>;
  private catLocation?: string;
  private catBody?: CrowdBody;
  /** A seat the cat found no way to, so it is not asked again each frame. */
  private catMissed?: Vector3;
  private catSurface?: CrowdSurface;
  private crowds: CrowdBody[][] = [];
  private lifts = new Map<string, SceneLift>();
  private shadowMarks = new ShadowMarks();
  private activeBoards = new Set<Vector3>();
  private nextBoardVisitors = new Map<Vector3, Figure>();
  private point = new Vector3();
  private direction = new Vector3();
  private nose = new Vector3(0, 0, -1);
  private view = new Vector3();
  private sceneVisible = true;
  private reduced = matchMedia('(prefers-reduced-motion: reduce)');
  private paused = false;
  private raf = 0;
  private lastFrame = 0;
  private lastActorFrame?: number;
  /** t-6313 step 5: something in the office moved or is doing something on the last frame (a figure walked, works, needs you, goes to
   *  the board, a flight flies). Without it the cat falls asleep and, once it sleeps, the loop stops until the next change. */
  private stirring = false;
  private stirNext = false;
  private dirty = true;
  private width = 1;
  private height = 1;
  private resize: ResizeObserver;
  private stopFonts: () => void;
  private intersection: IntersectionObserver;
  private theme: MutationObserver;
  private buildings: readonly OfficeBuilding[] = [];
  private selection?: OfficeSelection;

  constructor(
    private host: HTMLDivElement, private overlay: HTMLDivElement, private onUnavailable: () => void,
    private onVisit?: (location: OfficeSelection) => void,
    private onWalkTarget?: (target?: WalkTarget) => void,
    private onWalkExit?: () => void,
    private onBoard?: (projectId: string) => void,
    private onRecalls?: (cues: readonly RecallCue[]) => void,
    private onRepository?: () => void,
    /** t-5511: a right click on an agent's avatar or desk, with the viewport point it was at. */
    private onAgentMenu?: (agentId: string, x: number, y: number) => void,
    private onUserInput?: () => void,
  ) {
    this.palette = officePalette(host);
    this.renderer = new WebGLRenderer({ alpha: true, antialias: true, powerPreference: 'low-power' });
    this.renderer.toneMapping = ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = this.palette.daylight ? 1.05 : 1.15;
    this.renderer.shadowMap.enabled = true;
    // three.js 0.187 removed PCFSoftShadowMap: asked for it, the shadow map warns and draws PCFShadowMap (t-6510).
    this.renderer.shadowMap.type = PCFShadowMap;
    this.renderer.shadowMap.autoUpdate = false;
    const shadowRes = host.clientWidth > 0 && host.clientWidth < 700 ? 512 : 1024;
    this.sun.castShadow = true;
    this.sun.shadow.mapSize.set(shadowRes, shadowRes);
    this.sun.shadow.bias = -0.0005;
    this.sun.shadow.radius = 2;
    this.sun.shadow.normalBias = 0.025;
    // Before the light map below: a canvas that changes its size waits for everything drawn before it, and without a graphics card that
    // held the page for most of a second. `sizeCanvas` then finds the size already set.
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.5));
    this.sizeCanvas(Math.max(1, host.clientWidth), Math.max(1, host.clientHeight));
    const pmrem = new PMREMGenerator(this.renderer);
    const envScene = new RoomEnvironment();
    this.envRT = pmrem.fromScene(envScene, 0.04);
    envScene.dispose();
    pmrem.dispose();
    this.scene.environment = this.envRT.texture;
    this.scene.environmentIntensity = this.palette.daylight ? 0.52 : 0.34;
    this.oak = new TextureLoader().load(oakUrl, () => {
      if (this.renderer.domElement.isConnected) this.invalidate();
    });
    this.oak.colorSpace = SRGBColorSpace;
    this.oak.wrapS = this.oak.wrapT = RepeatWrapping;
    this.oak.repeat.set(2, 2);
    this.oak.anisotropy = Math.min(4, this.renderer.capabilities.getMaxAnisotropy());
    this.blocks = new Blocks(this.oak);
    // The dev server's renderer for `scripts/perf-office-matrix.mjs` (t-6313), which counts renders and shadow passes.
    if (import.meta.env.DEV) (window as unknown as { __officeRenderer?: WebGLRenderer }).__officeRenderer = this.renderer;
    const canvas = this.renderer.domElement;
    canvas.className = 'office-canvas';
    canvas.tabIndex = 0;
    canvas.setAttribute('role', 'group');
    canvas.setAttribute('aria-label', host.dataset.sceneLabel ?? '');
    canvas.addEventListener('webglcontextlost', this.onUnavailable);
    canvas.addEventListener('pointerdown', this.beginPick);
    canvas.addEventListener('pointermove', this.movePick);
    canvas.addEventListener('pointerup', this.pick);
    canvas.addEventListener('pointercancel', this.cancelPick);
    // Before OrbitControls' own (which only keeps the browser's menu away): an agent under the pointer opens its menu.
    canvas.addEventListener('contextmenu', this.agentMenu);
    host.append(canvas);
    this.controls = new OrbitControls(this.camera, canvas);
    this.controls.listenToKeyEvents(canvas);
    canvas.addEventListener('keydown', this.cameraKeyMoved);
    canvas.addEventListener('keydown', this.cameraKeyZoomed);
    this.controls.minDistance = 2.4;
    this.controls.maxDistance = 260;
    this.controls.maxPolarAngle = Math.PI / 2 - 0.025;
    this.controls.zoomToCursor = true;
    // t-6313 step 7: a drag, a pan or a zoom glides to a stop instead of halting with the pointer (off under reduced motion).
    this.controls.dampingFactor = CAMERA_DAMPING;
    this.controls.enableDamping = !this.reduced.matches;
    this.controls.addEventListener('change', this.invalidate);
    this.controls.addEventListener('start', this.cameraMoved);
    this.walker = new WalkControls(canvas, this.invalidate, this.inspect, () => this.onWalkExit?.());
    const lines = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    lines.setAttribute('class', 'office-label-lines');
    lines.setAttribute('aria-hidden', 'true');
    const leader = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    const anchors = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    anchors.setAttribute('class', 'office-label-anchors');
    lines.append(leader, anchors);
    this.overlay.prepend(lines);
    this.leaderPath = leader;
    this.anchorPath = anchors;

    this.sun.position.set(-7, 17, 7);
    this.fill.position.set(13, 5, -9);
    this.rim.position.set(8, 12, -16);
    this.scene.add(this.ambient, this.sun, this.sun.target, this.fill, this.rim, this.model, this.recallTrail.mesh);

    this.resize = new ResizeObserver(this.resizeToHost);
    // The tags' sizes are kept, and a font that arrives late changes them.
    this.stopFonts = onFontsLoaded(() => { this.labelSizes = new WeakMap(); this.invalidate(); });
    this.resize.observe(host);
    this.intersection = new IntersectionObserver(([entry]) => {
      this.sceneVisible = !!entry?.isIntersecting;
      this.visibility();
    });
    this.intersection.observe(host);
    this.theme = new MutationObserver(this.refreshTheme);
    this.theme.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });
    this.reduced.addEventListener('change', this.motionChanged);
    document.addEventListener('visibilitychange', this.visibility);
    this.syncFloorPulse();
    this.resizeToHost();
  }

  update(buildings: readonly OfficeBuilding[], selection?: OfficeSelection, route?: OfficeActivity, colours = this.colours) {
    this.colours = colours;
    this.buildings = buildings;
    this.selection = selection;
    const routeChanged = route?.key !== this.route?.key;
    this.route = route;
    // t-6313 O1: past a limit, what needs you is drawn (and so are the one chosen and a route's ends), and an offline machine never
    // takes an online one's lot; the tags (Office.tsx) read the same lists.
    const focus = { selection, route };
    const active = buildings.find((building) => building.id === selection?.machine);
    const visible = active ? [active] : shownBuildings(buildings, focus);
    const floorsOf = (building: OfficeBuilding) => shownFloors(building, focus);
    const desksOf = (building: OfficeBuilding, floor: OfficeFloor) => shownDesks(building, floor, active ? DESK_LIMIT : CAMPUS_DESKS, focus);
    const geometryKey = JSON.stringify([selection?.machine, selection?.floor, visible.map((building) => {
      const floors = floorsOf(building);
      const desks = floors.map((floor) => desksOf(building, floor));
      return [building.id, this.colours.get(building.id), building.online, gardenSeatIds(building, desks.flat()), floors.map((floor, index) => [floor.id, floor.hasBoard,
        // A state change repaints the desk and the mark in place.
        desks[index]!.map((a) => [a.id, a.kind, selection?.floor ? a.terminal : undefined, a.assigned, a.parentId]),
        // t-6313 step 9: who stands at the floor's hot-desk bench; a state change repaints a figure in place.
        active ? benchAgents(floor.agents, desks[index]!).map((a) => a.id) : [],
        taskColumns.map((status) => Math.min(4, floor.tasks.filter((task) => task.status === status).length)),
      ])];
    })]);
    const layoutKey = JSON.stringify([selection?.machine, selection?.floor, route?.key, visible.map((b) => b.id)]);
    if (layoutKey !== this.layoutKey) {
      this.layoutKey = layoutKey;
      for (const flight of this.flights) flight.model.visible = false;
      this.flights = [];
    }
    const cameraKey = JSON.stringify([layoutKey, selection?.agent]);
    let campusBoundsChanged = false;
    if (geometryKey !== this.geometryKey) {
      this.geometryKey = geometryKey;
      const previousFrames = this.campusFrames;
      this.rebuild(visible, floorsOf, desksOf);
      this.drawRoute();
      // A new or taller floor can change the fit while the campus remains selected.
      campusBoundsChanged = this.repositoryVisible && this.atHome &&
        (previousFrames.length !== this.campusFrames.length ||
          this.campusFrames.some((box, i) => !box.equals(previousFrames[i]!)));
    } else {
      if (routeChanged) this.drawRoute();
      this.restate(visible);
    }
    if (cameraKey !== this.cameraKey || campusBoundsChanged) {
      this.cameraKey = cameraKey;
      if (!this.walker.active) this.reset();
    }
    this.invalidate();
  }

  setTimeOfDay(preset: TimeOfDayPreset, instant = false) {
    if (this.timeOfDay === preset && !instant) return;
    this.timeOfDay = preset;
    const to = timeOfDayRig(preset, this.palette.daylight);
    if (instant || this.reduced.matches) {
      this.lightTween = undefined;
      this.applyTimeOfDayRig(to);
      this.invalidate();
      return;
    }
    this.lightTween = { from: this.snapshotRig(), to, start: performance.now(), duration: 600 };
    this.invalidate();
  }

  private snapshotRig(): TimeOfDayRig {
    const pos = this.sun.position.clone().sub(this.center);
    const scale = Math.max(1, this.shadowExtent);
    return {
      skyTop: this.host.style.getPropertyValue('--office-sky-top') || 'transparent',
      skyBottom: this.host.style.getPropertyValue('--office-sky-bottom') || 'transparent',
      sunColor: `#${this.sun.color.getHexString()}`,
      sunIntensity: this.sun.intensity,
      sunPosition: [pos.x / scale, pos.y / scale, pos.z / scale],
      ambientSky: `#${this.ambient.color.getHexString()}`,
      ambientGround: `#${this.ambient.groundColor.getHexString()}`,
      ambientIntensity: this.ambient.intensity,
      fillColor: `#${this.fill.color.getHexString()}`,
      fillIntensity: this.fill.intensity,
      rimColor: `#${this.rim.color.getHexString()}`,
      rimIntensity: this.rim.intensity,
      envIntensity: this.scene.environmentIntensity,
      exposure: this.renderer.toneMappingExposure,
      windowGlow: this.currentGlow,
    };
  }

  private applyTimeOfDayRig(rig: TimeOfDayRig) {
    this.renderer.toneMappingExposure = rig.exposure;
    this.scene.environmentIntensity = rig.envIntensity;
    this.ambient.color.set(rig.ambientSky);
    this.ambient.groundColor.set(rig.ambientGround);
    this.ambient.intensity = rig.ambientIntensity;
    this.sun.color.set(rig.sunColor);
    this.sun.intensity = rig.sunIntensity;
    const extent = Math.max(12, this.shadowExtent);
    this.sun.position.set(
      this.center.x + rig.sunPosition[0] * extent,
      this.center.y + Math.max(8, rig.sunPosition[1] * extent),
      this.center.z + rig.sunPosition[2] * extent,
    );
    this.fill.color.set(rig.fillColor);
    this.fill.intensity = rig.fillIntensity;
    this.rim.color.set(rig.rimColor);
    this.rim.intensity = rig.rimIntensity;
    this.renderer.shadowMap.needsUpdate = true;
    this.currentGlow = rig.windowGlow;
    this.blocks.setLighting(rig.windowGlow);
    for (const entry of this.buildingWindows.values()) entry.paint(entry.active, rig.windowGlow);
    if (rig.skyTop === 'transparent') {
      this.host.style.removeProperty('--office-sky-top');
      this.host.style.removeProperty('--office-sky-bottom');
    } else {
      this.host.style.setProperty('--office-sky-top', rig.skyTop);
      this.host.style.setProperty('--office-sky-bottom', rig.skyBottom);
    }
  }

  // Each figure takes its agent as it is now; one whose state changed is painted again (desk and mark), nothing rebuilt.
  private restate(buildings: readonly OfficeBuilding[]) {
    for (const building of buildings) {
      if (!building.online) continue;
      const windows = this.buildingWindows.get(building.id);
      let waiting = false;
      building.floors.forEach((floor, level) => {
        if (windows && level < windows.active.length) {
          windows.active[level] = floor.agents.some((a) => a.state === 'working' || a.state === 'needs-you');
        }
        const strips = this.floorStrips.get(officeKey(building.id, floor.id));
        const signal = floorSignal(floor.agents);
        waiting ||= signal === 'needs-you';
        if (strips && strips.signal !== signal) {
          strips.signal = signal;
          strips.paint(signal, this.floorPulse.track(strips.paint, signal === 'needs-you'));
        }
        for (const agent of floor.agents) {
          const figure = this.figures.get(agent.id);
          if (!figure) {
            const seat = this.benchSeats.get(agent.id);
            if (seat && seat.state !== agent.state) {
              seat.state = agent.state;
              this.bench?.paint(seat.index, figureColours(this.palette, agent, seat.colour, building.online).status);
            }
            continue;
          }
          if (figure.agent.state !== agent.state) {
            figure.paint(agent.state);
            // t-6313 step 11: a finish is marked with a stretch, started on its next drawn frame.
            figure.stretchAt = agent.state === 'finished' ? -1 : undefined;
            // Its label may now be wider or narrower: measured again on its next frame.
            this.labelSizes = new WeakMap();
          }
          figure.agent = agent;
        }
      });
      windows?.beacon?.(waiting);
      if (windows && this.currentGlow > 0) windows.paint(windows.active, this.currentGlow);
    }
  }

  private rebuild(
    buildings: readonly OfficeBuilding[], floorsOf: (building: OfficeBuilding) => OfficeFloor[], desksOf: (building: OfficeBuilding, floor: OfficeFloor) => OfficeAgent[],
  ) {
    const p = this.palette;
    const active = !!this.selection;
    const showFloor = !!this.selection?.floor;
    // t-6313 step 8: a campus of many buildings, none chosen, draws its agents as one batch of blocks (crowdDots.ts).
    const full = fullFigures(buildings.length, active);
    const dotColours: DotColours[] = [];
    const priorFigures = new Map(this.figures);
    // Flight models own resources from the previous geometry. Preserve routes across live state changes.
    const activeFlights = this.flights;
    this.renderer.toneMappingExposure = p.daylight ? 1.05 : 1.15;
    this.scene.environmentIntensity = p.daylight ? 0.52 : 0.34;
    const light = p.daylight ? p.porcelain : p.ink;
    this.ambient.color.copy(light).lerp(p.litGlass, 0.29);
    this.ambient.groundColor.copy(light).lerp(p.stone, 0.37);
    // Daylight leans on the sun rather than the sky light, so faces and floors shade apart instead of washing out (t-2536).
    this.ambient.intensity = p.daylight ? 0.65 : 0.95;
    this.sun.color.copy(light).lerp(p.wood, 0.10);
    this.sun.intensity = p.daylight ? 1.85 : 2.05;
    this.fill.color.copy(p.litGlass);
    this.fill.intensity = p.daylight ? 0.45 : 0.85;
    this.rim.color.copy(p.litGlass).lerp(light, 0.25);
    this.rim.intensity = p.daylight ? 0.65 : 1.05;
    for (const figure of this.figures.values()) figure.dispose();
    this.blocks.dispose();
    this.blocks = new Blocks(this.oak, !full);
    this.model.clear();
    this.walkRoom.clear();
    this.targets.length = 0;
    this.labels.clear();
    this.labelBodies.clear();
    this.labelSizes = new WeakMap();
    this.agentLabels.clear();
    this.labelFollowers.clear();
    this.figures.clear();
    this.crowds.length = 0;
    const previousLifts = this.lifts;
    this.lifts = new Map();
    this.catBody = undefined;
    this.catSurface = undefined;
    this.floorStrips.clear();
    this.buildingWindows.clear();
    this.floorPulse.clear();
    this.buildingPorts.clear();
    this.boardPorts.clear();
    this.agentPorts.clear();
    this.flights = [];
    this.trafficModels = { message: [], capsule: [], task: [] };
    const b = this.blocks;
    const plans = buildings.map((building) => {
      const floors = floorsOf(building);
      const levels = floors.length ? floors : [undefined];
      const deskGroups = levels.map((floor) => floor ? desksOf(building, floor) : []);
      // t-6313 step 9: past its desks, an open building's floor seats the rest at a hot-desk bench (bench.ts); the campus has none.
      const benchGroups = levels.map((floor, level) => floor && active ? benchAgents(floor.agents, deskGroups[level]!) : []);
      const seats = gardenSeatIds(building, deskGroups.flat());
      return { building, levels, deskGroups, benchGroups, seats, landscape: gardenLayout(seats.length) };
    });
    const gardenFront = plans.reduce((front, { landscape: { deck } }) => Math.max(front, deck.z + deck.depth / 2), 0);
    const campus = campusGrid(buildings.length, active, showFloor, gardenFront);
    const { lots: origins, width, depth, centerZ, courtZ } = campus;
    this.hub.set(0, 0.5, courtZ);
    this.repositoryVisible = !active;
    const parks = active ? [] : perimeterGardens(campus);
    plaza(b, p, origins, width, depth, centerZ, showFloor, parks);
    this.campusFrames = [new Box3(new Vector3(-width / 2, -0.97, centerZ - depth / 2),
      new Vector3(width / 2, -0.12, centerZ + depth / 2))];
    for (const { x, z } of parks) this.campusFrames.push(new Box3(
      new Vector3(x - PARK_W / 2, -0.18, z - PARK_D / 2), new Vector3(x + PARK_W / 2, 2.6, z + PARK_D / 2),
    ));
    this.post.set(0, 0.62, courtZ - POST_SETBACK);
    if (!showFloor) {
      courtyard(b, p, this.hub, this.post);
      this.labels.set('hub', this.hub.clone().add(new Vector3(0, 2.29, 0.2)));
      this.campusFrames.push(new Box3(new Vector3(-13.3, -0.18, courtZ - 3.45), new Vector3(13.3, 3.1, courtZ + pavilionFront)));
    }
    if (this.repositoryVisible) {
      const x = 9.45;
      const z = courtZ + 5.1;
      this.repositoryDock.set(x, 1.28, z - 2.42);
      repositoryBuilding(b, p, x, z);
      this.labels.set('repository', new Vector3(x, 4.96, z));
      const bounds = new Box3().setFromCenterAndSize(new Vector3(x, 2.17, z), new Vector3(6.6, 4.34, 4.22));
      this.targets.push({ bounds });
      this.campusFrames.push(new Box3(new Vector3(x - 4.45, -0.1, z - 2.97), new Vector3(x + 4.45, 5.55, z + 2.97)));
    }
    const runs = new Map<number, number>();
    for (const origin of origins) {
      const x = origin.x + 7.55;
      const z = origin.z + 4.65;
      runs.set(x, Math.min(z, runs.get(x) ?? z));
    }
    const ends = [...runs.keys(), 0];
    const alongTrunk = (x: number) => new Vector3(x, this.post.y, this.post.z);
    tube(b, p, alongTrunk(Math.min(...ends)), alongTrunk(Math.max(...ends)));
    for (const [x, z] of runs) tube(b, p, new Vector3(x, this.post.y, z), alongTrunk(x));
    b.add(this.post.x, this.post.y - 0.19, this.post.z, 1.42, 0.9, 0.87, p.lane);
    for (const side of [-1, 1]) b.add(side * 0.45, this.post.y + 0.28, this.post.z, 0.08, 0.07, 0.69, p.accent, true);

    let tallest = 0;
    let catRoute = showFloor ? undefined : courtyardCatRoute(this.hub);
    const benchColours: DotColours[] = [];
    const benchPlaces: { at: Vector3; heading: number; scale: number }[] = [];
    this.benchSeats = new Map();
    plans.forEach(({ building, levels, deskGroups, benchGroups, seats, landscape }, index) => {
      const base = origins[index]!;
      const deck = landscape.deck;
      const slotByAgent = new Map(seats.map((id, index) => [id, gardenSlot(landscape, index, seats.length)]));
      const crowd: CrowdBody[] = [];
      this.crowds.push(crowd);
      const maxLiftHeight = BASE_FLOOR_Y + (levels.length - 1) * LEVEL_H + LIFT_LANDING_TOP;
      const cabin = new LiftCabin(Math.min(maxLiftHeight, previousLifts.get(building.id)?.cabin.height ?? GARDEN_Y));
      const lift: LiftUse = { walkers: [], cabin };
      const gardenSurface = new CrowdSurface(
        new Vector3(base.x + deck.x, GARDEN_Y, base.z + deck.z),
        deck.width / 2, deck.depth / 2, landscape.obstacles, 0.21,
      );
      const style = houseStyle(p, building.id, building.online, this.colours.get(building.id));
      const paintWindows = buildingCore(b, p, base, levels.length, style, building.online, showFloor);
      this.buildingWindows.set(building.id, {
        beacon: !active && building.online
          ? roofBeacon(b, p, base, levels.length, this.floorPulse, building.floors.some((f) => floorSignal(f.agents) === 'needs-you'))
          : undefined,
        paint: paintWindows,
        active: levels.map((floor) => building.online && !!floor?.agents.some((a) => a.state === 'working' || a.state === 'needs-you')),
      });
      const view = officeGarden(b, p, base, style.facade, levels.length, landscape, building.online);
      const courtyardSeat = !showFloor && catRoute ? catSeatNear(catRoute, base) : undefined;
      this.model.add(view.car);
      this.lifts.set(building.id, { use: lift, cabin, view, shadowKey: `lift:${building.id}` });
      const port = new Vector3(base.x + 7.55, this.post.y, base.z + 4.65);
      this.buildingPorts.set(building.id, port);
      const topPort = port.clone().setY(1.33 + (levels.length - 1) * LEVEL_H);
      tube(b, p, port, topPort);
      levels.forEach((floor, level) => {
        const origin = base.clone().add(new Vector3(0, BASE_FLOOR_Y + level * LEVEL_H, -level * 0.9));
        const desks = deskGroups[level]!;
        const benchers = benchGroups[level]!;
        const bench = benchers.length ? benchLayout(benchers.length) : undefined;
        const obstacles = floorObstacles(desks.length, !!bench);
        const floorSurface = new CrowdSurface(origin, FLOOR_W / 2, FLOOR_D / 2, obstacles);
        const paintStrips = officeFloor(b, p, origin, floor, desks.length, building.online, showFloor, style.facade, bench);
        if (floor && building.online) {
          const signal = floorSignal(floor.agents);
          this.floorStrips.set(officeKey(building.id, floor.id), { signal, paint: paintStrips });
          this.floorPulse.track(paintStrips, signal === 'needs-you');
        }
        this.addTarget({ machine: building.id, floor: active ? floor?.id : undefined }, origin,
          new Vector3(FLOOR_W, 0.65, FLOOR_D), -0.02);
        if (!floor) return;
        let catFloor = false;
        if (showFloor) {
          this.walker.setObstacles(obstacles);
          if (building.online) {
            catRoute = officeCatRoute(origin, desks.length, !!bench);
            catFloor = !!catRoute;
            if (catRoute) {
              this.catBody = new CrowdBody(0.39, CAT_RADIUS, 3);
              this.catSurface = floorSurface;
              crowd.push(this.catBody);
            }
          }
          if (floor.hasBoard && floor.projectId) {
            const boardCenter = origin.clone().add(new Vector3(3.42, 0, -4.43));
            this.addTarget({ machine: building.id, floor: floor.id }, boardCenter, new Vector3(4.46, 1.7, 0.24), 0.94, 0, floor.board ?? floor.projectId);
          }
        }
        // Put floor pointers on the open front edge so every floor can be entered from the building view.
        this.labels.set(officeKey(building.id, floor.id), origin.clone().add(new Vector3(1.7, 0.35, 5.17)));
        const mail = port.clone().setY(origin.y + 0.91);
        postalStation(b, p, mail, origin.z + 4.65, style.facade, building.online);
        const board = origin.clone().add(new Vector3(BOARD_STOP.x, 0, BOARD_STOP.z));
        if (floor.hasBoard) {
          const key = boardKey(building.id, floor.id);
          this.boardPorts.set(key, board.clone().add(new Vector3(0, 1.24, 0)));
          this.labels.set(key, board.clone().add(new Vector3(0, 2.67, -0.5)));
        }
        const surface = showFloor && desks.length ? contactSurfaces(origin, base, deck) : undefined;
        if (bench) benchers.forEach((agent, i) => {
          const seat = bench.seats[i]!;
          const at = origin.clone().add(new Vector3(seat.x, DESK_MAT_TOP, seat.z));
          const colour = DESK_LIMIT + i;
          const { suit, shell, status } = figureColours(p, agent, colour, building.online);
          this.benchSeats.set(agent.id, { index: benchColours.length, state: agent.state, colour });
          benchColours.push({ body: suit, head: shell, state: status });
          benchPlaces.push({ at, heading: seat.heading, scale: bench.scale });
          // A click on a figure chooses its agent, which then gets a desk (shownDesks keeps the one chosen).
          if (showFloor && building.online) this.addTarget({ machine: building.id, floor: floor.id, agent: agent.id }, at,
            new Vector3(0.5 * bench.scale + 0.04, 1.62 * bench.scale, 0.4 * bench.scale + 0.04), 0.81 * bench.scale);
        });
        desks.forEach((agent, deskIndex) => {
          const { x, z } = deskPosition(deskIndex);
          const at = origin.clone().add(new Vector3(x, 0, z));
          const paintDesk = desk(b, p, at, agent, building.online, showFloor);
          if (!building.online) return;
          if (showFloor) this.addTarget({ machine: building.id, floor: floor.id, agent: agent.id },
            at, new Vector3(1.76, 1.60, 1.67), 0.80, -0.37);
          const figure = avatar(b, p, agent, deskIndex, building.online, showFloor);
          let dot: number | undefined;
          if (!full) {
            // Its own body and state block stay hidden; the needs-you mark and halo stay its own, to read from afar.
            for (const part of figure.human.children) if (part !== figure.marker && part !== figure.halo) part.visible = false;
            figure.stateMark.visible = false;
            const { suit, shell, status } = figureColours(p, agent, deskIndex, building.online);
            dot = dotColours.length;
            dotColours.push({ body: suit, head: shell, state: status });
          }
          const catSeat = !catRoute ? undefined : showFloor ? (catFloor ? catSeatAtDesk(catRoute, deskIndex) : undefined) : courtyardSeat;
          const stop = slotByAgent.get(agent.id)!;
          const gardens = gardenRoutes(origin, base, desks.length, deskIndex, landscape, stop.court, !!bench);
          const home = gardens.commute.points[0]!;
          figure.human.position.copy(home);
          if (!active && full) figure.human.scale.multiplyScalar(1.18);
          this.model.add(figure.human);
          const labelHeight = 2.75 - (deskIndex % 3) * 0.26;
          const previous = priorFigures.get(agent.id);
          const seat = level * DESK_LIMIT + deskIndex + 1;
          const sameLot = previous?.home.equals(home) && previous.gardens.loop.points[0]?.equals(gardens.loop.points[0]!);
          const body = new CrowdBody(0.40, AGENT_RADIUS);
          crowd.push(body);
          const trip = previous ? projectTrip(previous.trip, previous.gardens, gardens)
            : settledTrip(gardenPosition(gardens, onBreak(agent, building.online), stop.slot, stop.slots));
          if (sameLot && previous) figure.human.position.copy(previous.human.position);
          else placeInGarden(gardens, trip, figure.human.position);
          const paintDot = (state: OfficeAgent['state']) => {
            if (dot === undefined) return;
            figure.stateMark.visible = false;
            this.dots?.paint(dot, figureColours(this.palette, { ...agent, state }, deskIndex, building.online).status);
          };
          const actor: Figure = { ...figure, dot, paint: (state) => { paintDesk(state); figure.paint(state); paintDot(state); }, home, board, agent, catSeat,
            live: building.online, labelHeight,
            shadow: surface ? { index: this.figures.size, surface } : undefined, gardens, trip, seat, heading: previous?.heading ?? 0, stride: previous?.stride ?? 0,
            crowd: body, floorSurface, gardenSurface, lift, gardenSlot: stop.slot, gardenSlots: stop.slots, resting: false,
            boardWalkSeconds: gardens.board.length / BOARD_SPEED, boardDistance: 0, atBoard: false,
            pendingVisit: previous?.pendingVisit, visitSeconds: previous?.visitSeconds, task: previous?.task, stretchAt: previous?.stretchAt };
          lift.walkers.push(actor);
          this.figures.set(agent.id, actor);
          this.targets.push({ location: { machine: building.id, floor: floor.id, agent: agent.id },
            bounds: new Box3(), walker: actor });
          const tag = at.clone().add(new Vector3(0, labelHeight, 0.2));
          this.labels.set(officeKey(building.id, floor.id, agent.id), tag);
          this.agentLabels.set(agent.id, tag);
          this.agentPorts.set(agent.id, mail);
        });
        // The iguana lives on the meeting table, which a hot-desk bench replaces (t-6313 step 9).
        if (active && building.online && level === levels.length - 1 && !bench) {
          const lizard = iguana(b, p);
          lizard.position.copy(origin).add(new Vector3(4.28, showFloor ? 0.863 : 0.809, 0.18));
          lizard.rotation.y = -Math.PI / 2;
          this.model.add(lizard);
        }
      });
      const top = 0.42 + (levels.length - 1) * LEVEL_H;
      tallest = Math.max(top, tallest);
      const frame = new Box3(
        new Vector3(base.x - 8.75, -0.18, base.z - 5.75 - (levels.length - 1) * 0.9),
        new Vector3(base.x + 8.05, top + 3.9, base.z + deck.z + deck.depth / 2 + 0.12),
      );
      this.campusFrames.push(frame);
      this.labels.set(officeKey(building.id), base.clone().add(new Vector3(0, top + 3.34, -(levels.length - 1) * 0.9)));
      // The building itself, without the room the camera's frame keeps above its roof for the tags.
      this.labelBodies.set(officeKey(building.id), new Box3(frame.min.clone(), new Vector3(frame.max.x, top + 2.45, frame.max.z)));
    });

    // Helper relationships are local to the same visible floor, even if a remote helper was started elsewhere.
    for (const figure of this.figures.values()) {
      const parent = figure.agent.parentId ? this.figures.get(figure.agent.parentId) : undefined;
      if (!parent || parent.board !== figure.board) continue;
      const from = figure.home;
      const to = parent.home;
      for (let i = 1; i < 9; i++) {
        this.point.lerpVectors(from, to, i / 9);
        b.add(this.point.x, this.point.y + 0.062, this.point.z, 0.085, 0.018, 0.085, p.accent, true);
      }
    }
    const catLocation = this.selection?.floor ? officeKey(this.selection.machine, this.selection.floor) : 'courtyard';
    const priorPatrol = this.catLocation === catLocation ? this.cat?.patrol : undefined;
    this.cat = catRoute ? officeCat(b, p, catRoute, priorPatrol) : undefined;
    this.catLocation = catLocation;
    if (this.cat) {
      this.model.add(this.cat.model);
      if (!this.catBody) {
        this.catBody = new CrowdBody(0.39, CAT_RADIUS, 3);
        this.crowds.push([this.catBody]);
      }
    }
    b.flush(this.model);
    this.dots = dotColours.length ? new CrowdDots(b.figure(CrowdDots.parts(dotColours))) : undefined;
    if (this.dots) this.model.add(this.dots.mesh);
    const bench = benchColours.length ? new CrowdDots(b.figure(CrowdDots.parts(benchColours))) : undefined;
    this.bench = bench;
    if (bench) {
      benchPlaces.forEach(({ at, heading, scale }, i) => bench.place(i, at, heading, scale));
      bench.flush();
      this.model.add(bench.mesh);
    }
    this.shadows = showFloor && this.figures.size
      ? new ContactShadows(b.contactShadowBatch(this.figures.size, p.daylight ? p.shadow.clone().lerp(p.line, 0.10) : p.back))
      : undefined;
    if (this.shadows) this.model.add(this.shadows.mesh);
    if (showFloor) {
      roomInterior(b, p);
      b.flush(this.walkRoom);
      this.walkRoom.visible = this.walker.active;
      this.model.add(this.walkRoom);
    }

    this.frame.makeEmpty();
    if (this.repositoryVisible) {
      for (const box of this.campusFrames) this.frame.union(box);
    } else {
      for (const origin of origins) {
        if (showFloor) {
          // One floor: its room only (the desks, the board and the lounge), so the desks and their labels are large enough to read;
          // the garden and the street stay in reach by orbiting or zooming out.
          this.frame.expandByPoint(new Vector3(origin.x - 6.1, 0, origin.z - 5.0 - (tallest / LEVEL_H) * 0.9));
          this.frame.expandByPoint(new Vector3(origin.x + 6.1, tallest + 1.6, origin.z + 5.4));
          continue;
        }
        if (active) {
          // One building (audit Round 2 Gap 10): its floors, lift and board wall fill the pane, so each floor's tag reads; the lot
          // and the street stay at the edges.
          this.frame.expandByPoint(new Vector3(origin.x - 7.3, 0, origin.z - 5.3 - (tallest / LEVEL_H) * 0.9));
          this.frame.expandByPoint(new Vector3(origin.x + 6.0, tallest + 2.7, origin.z + 5.4));
          continue;
        }
        this.frame.expandByPoint(new Vector3(origin.x - 7.8, 0, origin.z - 5.2 - (tallest / LEVEL_H) * 0.9));
        this.frame.expandByPoint(new Vector3(origin.x + 8.5, tallest + 3.9, origin.z + 9.90));
      }
      if (!active) {
        this.frame.expandByPoint(new Vector3(-12.2, 0, courtZ + 2.7));
        this.frame.expandByPoint(new Vector3(12.2, 0, courtZ + 2.7));
      }
    }
    this.frame.getCenter(this.center);
    const frameSize = this.frame.getSize(new Vector3());
    const shadowExtent = Math.max(12, frameSize.x, frameSize.z) * 0.72;
    this.shadowExtent = shadowExtent;
    this.sun.target.position.copy(this.center);
    this.sun.target.updateMatrixWorld();
    const shadowCam = this.sun.shadow.camera;
    shadowCam.left = -shadowExtent;
    shadowCam.right = shadowExtent;
    shadowCam.top = shadowExtent;
    shadowCam.bottom = -shadowExtent;
    shadowCam.near = 1;
    shadowCam.far = Math.max(60, shadowExtent * 3.5);
    shadowCam.updateProjectionMatrix();
    this.applyTimeOfDayRig(timeOfDayRig(this.timeOfDay, p.daylight));
    for (const flight of activeFlights) this.flights.push({ ...flight, model: this.flightModel(flight.kind, this.flights) });
    this.drawActors(performance.now());
  }

  animate(activity: readonly OfficeActivity[]) {
    if (this.paused || this.reduced.matches || !this.sceneVisible || document.hidden) return;
    const now = performance.now();
    for (const event of activity.slice(-MAX_FLIGHTS)) {
      const path = this.flightPath(event);
      const to = this.figures.get(event.to);
      if (path && to && event.kind === 'task') to.pendingVisit = { title: event.task, queuedAt: to.pendingVisit?.queuedAt ?? now };
      if (!path) continue;
      if (this.flights.length === MAX_FLIGHTS) this.flights.shift()!.model.visible = false;
      const model = this.flightModel(event.kind, this.flights);
      const duration = event.kind === 'capsule' ? Math.min(5200, 1250 + path.getLength() * 62) : FLIGHT_MS;
      this.flights.push({ start: now, path, model, kind: event.kind, duration });
    }
    this.invalidate();
  }

  setRepositoryNode(node?: string, board?: string) {
    if (node === this.repositoryNode && board === this.repositoryBoard) return;
    this.repositoryNode = node;
    this.repositoryBoard = board;
    this.drawRoute();
    this.invalidate();
  }

  deliverRepository(node: string, count: number, board?: string) {
    if (this.paused || this.reduced.matches || !this.sceneVisible || document.hidden) return;
    const route = this.repositoryPath(node, board);
    if (!route || count === 0) return;
    const start = performance.now();
    for (let i = 0; i < Math.min(3, count); i++) {
      if (this.flights.length === MAX_FLIGHTS) this.flights.shift()!.model.visible = false;
      const model = this.flightModel('task', this.flights);
      model.visible = false;
      this.flights.push({ start: start + i * 360, path: route, model, kind: 'task', duration: 3100 });
    }
    this.invalidate();
  }

  private repositoryPath(node?: string, board?: string) {
    if (!this.repositoryVisible) return;
    const end = board ? this.boardPorts.get(board) : (node ? this.buildingPorts.get(node)?.clone().add(new Vector3(0, 0.8, 0)) : undefined);
    if (!end) return;
    const start = this.repositoryDock.clone();
    const middle = start.clone().lerp(end, 0.5);
    middle.y += Math.max(4, start.distanceTo(end) * 0.32);
    return new QuadraticBezierCurve3(start, middle, end);
  }

  private flightPath(event: OfficeActivity) {
    if (event.kind === 'capsule') return this.tubeRoute(event);
    const to = this.figures.get(event.to);
    const from = event.from ? this.figures.get(event.from) : undefined;
    if (!to || (event.kind === 'message' && !from)) return undefined;
    const start = (from?.home ?? to.board).clone().add(new Vector3(0, 1.37, 0));
    const recipient = event.kind === 'task' && to.trip.commute > 0 ? to.human.position : to.home;
    const end = recipient.clone().add(new Vector3(0, 1.42, 0));
    const middle = start.clone().lerp(end, 0.5);
    middle.y += Math.max(1.4, start.distanceTo(end) * 0.21);
    if (start.distanceToSquared(end) < 0.01) middle.x += 1.5;
    return new QuadraticBezierCurve3(start, middle, end);
  }

  private drawRoute() {
    this.clearRoute();
    const path = this.route ? this.flightPath(this.route) : this.repositoryPath(this.repositoryNode, this.repositoryBoard);
    if (!path) return;
    const color = this.palette.accent.clone().lerp(this.palette.ink, this.palette.daylight ? 0.2 : 0.72);
    const radius = this.route?.kind === 'capsule' ? 0.23 : 0.13;
    this.tracer = new Mesh(new TubeGeometry(path, 96, radius, 6, false), new MeshBasicMaterial({ color }));
    this.model.add(this.tracer);
  }

  private clearRoute() {
    if (!this.tracer) return;
    this.model.remove(this.tracer);
    this.tracer.geometry.dispose();
    this.tracer.material.dispose();
    this.tracer = undefined;
  }

  private addTarget(location: OfficeSelection, at: Vector3, size: Vector3, y: number, z = 0, board?: string) {
    const center = at.clone().add(new Vector3(0, y, z));
    this.targets.push({ location, board, bounds: new Box3().setFromCenterAndSize(center, size) });
  }

  private beginPick = (event: PointerEvent) => {
    this.press = !this.walker.active && event.isPrimary && event.button === 0 ? { id: event.pointerId, x: event.clientX, y: event.clientY } : undefined;
    if (event.button === 2) this.rightPress = { x: event.clientX, y: event.clientY };
  };

  /** t-5511: a right click on an agent opens that agent's menu, as its card does elsewhere. A right drag pans the camera: where the menu
   *  event comes after the button goes up (Windows, Linux), a drag opens none; macOS sends it as the button goes down. In walk mode the
   *  pointer steers, so nothing opens. */
  private agentMenu = (event: MouseEvent) => {
    const press = this.rightPress;
    this.rightPress = undefined;
    if (this.walker.active || !this.onAgentMenu) return;
    if (press && Math.hypot(event.clientX - press.x, event.clientY - press.y) > 6) return;
    const rect = this.renderer.domElement.getBoundingClientRect();
    const at = new Vector2((event.clientX - rect.x) * 2 / rect.width - 1, 1 - (event.clientY - rect.y) * 2 / rect.height);
    const agent = this.hit(at, Infinity, false)?.location?.agent;
    if (!agent) return;
    event.preventDefault();
    event.stopPropagation();
    this.onAgentMenu(agent, event.clientX, event.clientY);
  };

  private movePick = (event: PointerEvent) => {
    if (this.press && event.pointerId === this.press.id && Math.hypot(event.clientX - this.press.x, event.clientY - this.press.y) > 6) this.cancelPick();
  };

  private cancelPick = () => { this.press = undefined; };

  private pick = (event: PointerEvent) => {
    this.movePick(event);
    if (event.pointerId !== this.press?.id) return;
    this.cancelPick();
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.cursor.set((event.clientX - rect.x) * 2 / rect.width - 1, 1 - (event.clientY - rect.y) * 2 / rect.height);
    this.activate(this.hit(this.cursor, Infinity, false));
  };

  private hit(cursor: Vector2, range: number, walk: boolean) {
    this.camera.updateMatrixWorld();
    this.ray.setFromCamera(cursor, this.camera);
    let winner: SceneTarget | undefined;
    let closest = range * range;
    for (const target of this.targets) {
      if (walk && !target.board && !target.location?.agent) continue;
      if (target.walker) {
        if (target.walker.trip.commute <= 0) continue;
        const { x, y, z } = target.walker.human.position;
        target.bounds.min.set(x - 0.45, y, z - 0.35);
        target.bounds.max.set(x + 0.45, y + 1.48, z + 0.35);
      }
      if (!this.ray.ray.intersectBox(target.bounds, this.point)) continue;
      const distance = this.ray.ray.origin.distanceToSquared(this.point);
      if (distance < closest) {
        closest = distance;
        winner = target;
      }
    }
    return winner;
  }

  private activate(target?: SceneTarget) {
    if (target?.board) this.onBoard?.(target.board);
    else if (target?.location) this.onVisit?.(target.location);
    else if (target) this.onRepository?.();
  }

  inspect = () => {
    if (!this.walker.active) return;
    this.activate(this.hit(this.cursor.set(0, 0), 3.25, true));
  };

  private updateWalkView() {
    const { x, z, yaw, pitch } = this.walker.pose;
    const eye = BASE_FLOOR_Y + 1.50;
    this.camera.position.set(x, eye, z);
    this.camera.lookAt(this.direction.set(x + Math.sin(yaw) * Math.cos(pitch),
      eye + Math.sin(pitch), z - Math.cos(yaw) * Math.cos(pitch)));
    const hit = this.hit(this.cursor.set(0, 0), 3.25, true);
    const id = hit?.location?.agent;
    const kind = hit?.board ? 'board' : id ? 'agent' : undefined;
    const aimedId = this.aimed?.kind === 'agent' ? this.aimed.id : undefined;
    if (kind === this.aimed?.kind && aimedId === id) return;
    this.aimed = kind === 'board' ? { kind } : id ? { kind: 'agent', id } : undefined;
    this.onWalkTarget?.(this.aimed);
  }

  setWalk(active: boolean) {
    if (active && !this.selection?.floor) return;
    if (this.walker.active === active) return;
    this.controls.enabled = !active;
    this.walkRoom.visible = active;
    this.renderer.domElement.setAttribute('aria-label', this.host.dataset.sceneLabel ?? '');
    this.camera.fov = active ? 60 : 35;
    this.camera.updateProjectionMatrix();
    if (active) {
      this.atHome = false;
      this.walker.start();
      this.updateWalkView();
    } else {
      this.walker.end();
      this.aimed = undefined;
      this.onWalkTarget?.(undefined);
      this.reset();
    }
  }

  walkPad(input: WalkInput, pressed: boolean) { this.walker.press(input, pressed); }
  walkNudge(input: WalkInput) { this.walker.nudge(input); }

  private tubeRoute(event: OfficeActivity) {
    const branch = (agent?: string, machine?: string) => {
      const port = machine ? this.buildingPorts.get(machine) : undefined;
      if (!port) return [];
      const mail = agent ? this.agentPorts.get(agent) ?? port : port;
      return [mail, port, new Vector3(port.x, this.post.y, this.post.z)];
    };
    const source = branch(event.from, event.fromMachine);
    const target = branch(event.to, event.toMachine);
    if (!source.length && !target.length) return undefined;
    const points = [...source, this.post, ...target.reverse()];
    const path = new CurvePath<Vector3>();
    for (let i = 1; i < points.length; i++) {
      if (!points[i - 1]!.equals(points[i]!)) path.add(new LineCurve3(points[i - 1]!, points[i]!));
    }
    return path.curves.length ? path : undefined;
  }

  private flightModel(kind: OfficeActivity['kind'], flights: readonly Flight[]): Group {
    const pool = this.trafficModels[kind];
    const idle = pool.find((model) => !flights.some((flight) => flight.model === model));
    if (idle) return idle;
    const model = kind === 'capsule' ? capsule(this.blocks, this.palette) : paper(this.blocks, this.palette, kind);
    this.model.add(model);
    pool.push(model);
    return model;
  }

  reset = () => {
    if (this.walker.active) { this.walker.reset(); return; }
    this.atHome = true;
    const figure = this.selection?.agent ? this.figures.get(this.selection.agent) : undefined;
    const picked = figure?.human;
    // An agent on a break sits in the garden: its close-up frames its desk, the place that says whose it is, not the bench (t-2536).
    const atDesk = !!figure && onBreak(figure.agent, figure.live);
    const anchor = atDesk ? figure.home : picked?.position;
    let target = anchor ? anchor.clone().add(new Vector3(0, 0.72, -0.07)) : this.center;
    const view = this.view;
    const right = new Vector3(0, 1, 0);
    if (this.plan) view.set(0, 1, 0.005);
    // An agent up close: from higher and a little farther, so its screen and desk read and the plants beside it stay below the view.
    else if (picked) view.set(0.92, 1.12, -0.5).applyAxisAngle(right, atDesk ? 0 : picked.rotation.y);
    else if (this.repositoryVisible && this.campusFrames.length) view.set(0.36, 1.12, 1.32);
    else view.set(0.64, 1.05, 1.16);
    view.normalize();
    right.cross(view).normalize();
    const up = new Vector3().crossVectors(view, right);
    const vertical = Math.tan(this.camera.fov * Math.PI / 360) * 0.79;
    let distance = picked ? 6.3 : 10;
    if (this.repositoryVisible && this.campusFrames.length) {
      // t-3145: the campus tags (a building's name, and over it "N need you") stand above the roofs; a short canvas keeps
      // CAMPUS_TAG_ROOM px for them at the top, instead of letting them pile there over each other. On a narrow stage the title card
      // and the controls cover the canvas's top and bottom (`setInsets`): the campus and its tags go between them.
      const half = Math.tan(this.camera.fov * Math.PI / 360);
      // The roofs may go low (to 0.05 of the half height above centre) so the tags clear the card; the ground keeps 0.3 below.
      const bound = (px: number, least: number) => half * Math.max(least, Math.min(0.79, 1 - 2 * px / Math.max(1, this.height)));
      ({ target, distance } = fitCampus(this.campusFrames, target, view, right, up, half * 0.92 * this.camera.aspect,
        bound(this.insets.bottom, 0.3), bound(this.insets.top > 0 ? CAMPUS_TAG_ROW + this.insets.top : CAMPUS_TAG_ROOM, 0.05)));
    } else if (!picked && !this.frame.isEmpty()) {
      // Fit the architecture and labels to the actual pane, including a narrow pane beside other panels.
      for (const x of [this.frame.min.x, this.frame.max.x]) {
        for (const y of [this.frame.min.y, this.frame.max.y]) {
          for (const z of [this.frame.min.z, this.frame.max.z]) {
            const point = this.point.set(x, y, z).sub(target);
            distance = Math.max(distance, point.dot(view) + Math.max(Math.abs(point.dot(right)) / (vertical * this.camera.aspect), Math.abs(point.dot(up)) / vertical));
          }
        }
      }
    }
    this.controls.maxDistance = Math.max(260, distance * 1.2);
    this.controls.maxTargetRadius = Math.max(15, distance);
    this.easeCamera(target, distance, view, false);
  };

  /** Shared camera tween (reused by navigation reset and Tour). Instant on first frame or under reduced motion. */
  easeCamera(target: Vector3, distance: number, view: Vector3, instant = false) {
    const toPos = target.clone().addScaledVector(view, distance);
    if (instant || this.reduced.matches || !this.cameraTweenReady) {
      this.cameraTweenReady = true;
      this.cameraTween = undefined;
      this.controls.target.copy(target);
      this.controls.cursor.copy(this.center);
      this.camera.position.copy(toPos);
      this.controls.update();
      this.invalidate();
      return;
    }
    this.controls.cursor.copy(this.center);
    this.cameraTween = {
      fromTarget: this.controls.target.clone(),
      toTarget: target.clone(),
      fromPos: this.camera.position.clone(),
      toPos,
      start: performance.now(),
      duration: 350,
    };
    this.invalidate();
  }

  /** t-3145: how far the title card reaches down over the canvas, and the controls up, in CSS px (0 where they leave the campus alone,
   *  as the title does on a wide stage). The campus is framed between them the next time the camera is at home. */
  setInsets(top: number, bottom: number, labelTop = top) {
    const frameChanged = Math.abs(top - this.insets.top) >= 1 || Math.abs(bottom - this.insets.bottom) >= 1;
    if (!frameChanged && Math.abs(labelTop - this.insets.labelTop) < 1) return;
    this.insets = { top, bottom, labelTop };
    if (frameChanged && this.atHome) this.reset();
    else this.invalidate(); // A wider title can move the labels without moving the camera.
  }

  setPlan(plan: boolean) {
    if (this.plan === plan) return;
    this.plan = plan;
    this.reset();
  }

  private cameraMoved = () => {
    this.atHome = false;
    this.cameraTween = undefined;
    this.onUserInput?.();
  };

  // OrbitControls handles arrows without emitting the pointer and wheel "start" event.
  private cameraKeyMoved = (event: KeyboardEvent) => {
    const { LEFT, RIGHT, UP, BOTTOM } = this.controls.keys;
    if (this.controls.enabled && event.defaultPrevented &&
        (event.code === LEFT || event.code === RIGHT || event.code === UP || event.code === BOTTOM)) {
      this.cameraMoved();
    }
  };

  /** t-6313 step 10: + and − (or Page Up and Page Down) zoom toward what the camera looks at, a step a press. */
  private cameraKeyZoomed = (event: KeyboardEvent) => {
    const direction = keyZoom(event);
    if (!direction || !this.controls.enabled || !this.controls.enableZoom) return;
    event.preventDefault();
    this.cameraMoved();
    const { target, minDistance, maxDistance } = this.controls;
    const offset = this.keyOffset.copy(this.camera.position).sub(target);
    offset.setLength(zoomedDistance(offset.length(), direction, minDistance, maxDistance));
    this.camera.position.copy(target).add(offset);
    this.controls.update();
  };
  private readonly keyOffset = new Vector3();

  setPaused(paused: boolean) {
    if (paused === this.paused) return;
    this.paused = paused;
    this.motionChanged();
  }

  private motionChanged = () => {
    this.syncFloorPulse();
    this.controls.enableDamping = !this.reduced.matches;
    if (this.paused || this.reduced.matches) {
      for (const flight of this.flights) flight.model.visible = false;
      this.flights = [];
      for (const figure of this.figures.values()) {
        figure.visitSeconds = undefined;
        figure.pendingVisit = undefined;
        figure.task = undefined;
      }
    }
    this.invalidate();
  };

  private refreshTheme = () => {
    const key = JSON.stringify([document.documentElement.getAttribute('style'), document.documentElement.dataset.theme]);
    if (key === this.themeKey) return;
    this.themeKey = key;
    this.palette = officePalette(this.host);
    // The rebuild applies the current time in the new palette. A pending fade still targets the old one.
    this.lightTween = undefined;
    this.geometryKey = '';
    this.update(this.buildings, this.selection, this.route);
  };

  /** Only a size that differs is set: setting the same one again empties the canvas and waits for what was drawn, too. */
  private sizeCanvas(width: number, height: number) {
    const { domElement: canvas } = this.renderer;
    const ratio = this.renderer.getPixelRatio();
    if (canvas.width === Math.floor(width * ratio) && canvas.height === Math.floor(height * ratio)) return;
    this.renderer.setSize(width, height, false);
  }

  private resizeToHost = () => {
    // The Office was left: its room is out of the page, so it measures nothing. A new size would wait for all that is still being drawn.
    if (!this.host.isConnected) return;
    this.width = Math.max(1, this.host.clientWidth);
    this.height = Math.max(1, this.host.clientHeight);
    this.camera.aspect = this.width / this.height;
    this.camera.updateProjectionMatrix();
    this.sizeCanvas(this.width, this.height);
    // A tag may draw compact or whole at the new size (office.css, t-3145): measured again on its next frame.
    this.labelSizes = new WeakMap();
    if (this.atHome) this.reset();
    this.invalidate();
  };

  private syncFloorPulse() {
    this.floorPulse.setEnabled(!this.paused && !this.reduced.matches && this.sceneVisible && !document.hidden);
  }

  private visibility = () => {
    this.syncFloorPulse();
    if (!this.sceneVisible || document.hidden) {
      this.walker.stop();
      this.lastActorFrame = undefined;
      cancelAnimationFrame(this.raf);
      this.raf = 0;
      return;
    }
    this.invalidate();
  };

  private invalidate = () => {
    this.dirty = true;
    if (!this.raf && this.sceneVisible && !document.hidden) this.raf = requestAnimationFrame(this.tick);
  };

  private advanceTweens(now: number) {
    let active = false;
    if (this.lightTween) {
      const { from, to, start, duration } = this.lightTween;
      const raw = Math.min(1, Math.max(0, (now - start) / duration));
      const t = 1 - (1 - raw) ** 3;
      const lerpColor = (a: string, b: string) => `#${new Color(a).lerp(new Color(b), t).getHexString()}`;
      const lerpNum = (a: number, b: number) => a + (b - a) * t;
      this.applyTimeOfDayRig({
        skyTop: to.skyTop === 'transparent' && raw >= 1 ? 'transparent' : lerpColor(from.skyTop === 'transparent' ? (this.palette.daylight ? '#f7f9fd' : '#10141f') : from.skyTop, to.skyTop === 'transparent' ? (this.palette.daylight ? '#f7f9fd' : '#10141f') : to.skyTop),
        skyBottom: to.skyBottom === 'transparent' && raw >= 1 ? 'transparent' : lerpColor(from.skyBottom === 'transparent' ? (this.palette.daylight ? '#f7f9fd' : '#10141f') : from.skyBottom, to.skyBottom === 'transparent' ? (this.palette.daylight ? '#f7f9fd' : '#10141f') : to.skyBottom),
        sunColor: lerpColor(from.sunColor, to.sunColor),
        sunIntensity: lerpNum(from.sunIntensity, to.sunIntensity),
        sunPosition: [
          lerpNum(from.sunPosition[0], to.sunPosition[0]),
          lerpNum(from.sunPosition[1], to.sunPosition[1]),
          lerpNum(from.sunPosition[2], to.sunPosition[2]),
        ],
        ambientSky: lerpColor(from.ambientSky, to.ambientSky),
        ambientGround: lerpColor(from.ambientGround, to.ambientGround),
        ambientIntensity: lerpNum(from.ambientIntensity, to.ambientIntensity),
        fillColor: lerpColor(from.fillColor, to.fillColor),
        fillIntensity: lerpNum(from.fillIntensity, to.fillIntensity),
        rimColor: lerpColor(from.rimColor, to.rimColor),
        rimIntensity: lerpNum(from.rimIntensity, to.rimIntensity),
        envIntensity: lerpNum(from.envIntensity, to.envIntensity),
        exposure: lerpNum(from.exposure, to.exposure),
        windowGlow: lerpNum(from.windowGlow, to.windowGlow),
      });
      if (raw >= 1) this.lightTween = undefined;
      else active = true;
    }
    if (this.cameraTween) {
      const { fromTarget, toTarget, fromPos, toPos, start, duration } = this.cameraTween;
      const raw = Math.min(1, Math.max(0, (now - start) / duration));
      const t = 1 - (1 - raw) ** 3;
      this.controls.target.lerpVectors(fromTarget, toTarget, t);
      this.camera.position.lerpVectors(fromPos, toPos, t);
      // Step 7: the tween owns the camera. Without damping for this update, a drag's leftover glide is spent at once and cleared,
      // so it cannot pull the camera off the tween's path.
      const damping = this.controls.enableDamping;
      this.controls.enableDamping = false;
      this.controls.update();
      this.controls.enableDamping = damping;
      if (raw >= 1) this.cameraTween = undefined;
      else active = true;
    }
    return active;
  }

  private tick = (now: number) => {
    this.raf = 0;
    const animate = !this.paused && !this.reduced.matches;
    const tweening = this.advanceTweens(now);
    // t-6313 step 7: the camera still gliding after a drag. OrbitControls moves it a step each update while damping is on.
    const gliding = !tweening && this.controls.enabled && this.controls.enableDamping && this.controls.update();
    const changed = tweening || gliding || (this.walker.active && this.walker.advance(now)) || this.dirty;
    if (changed || (animate && now - this.lastFrame >= 1000 / 30)) {
      this.dirty = false;
      this.lastFrame = now;
      this.drawActors(now);
      if (this.walker.active && changed) this.updateWalkView();
      // t-6313 step 6: the shadow map follows real movement (shadowPass.ts), not every animated frame.
      if (animate && this.castersMoved(now)) this.renderer.shadowMap.needsUpdate = true;
      const shadowPass = this.renderer.shadowMap.needsUpdate;
      this.renderer.render(this.scene, this.camera);
      if (shadowPass) this.shadowMarks.commit(now);
      this.placeLabels();
    }
    // One frame is asked for at a time. A tween's controls.update() fires 'change' → invalidate(), which may have asked already this
    // frame; a second request would start another loop beside this one, and each tween frame would add one more (t-6313 step 7).
    // t-6313 step 5: the loop runs while something moves; a quiet office with its cat asleep is drawn once and left still.
    const stirring = this.stirring || this.flights.length > 0 || (!!this.cat && !this.cat.patrol.asleep);
    if (!this.raf && (tweening || gliding || (animate && stirring) || this.walker.moving)) {
      this.raf = requestAnimationFrame(this.tick);
    }
  };

  private drawActors(now: number) {
    const moving = !this.paused && !this.reduced.matches;
    const seconds = moving && this.lastActorFrame !== undefined ? Math.min(0.055, Math.max(0, now - this.lastActorFrame) / 1000) : 0;
    this.lastActorFrame = now;
    const time = moving ? now / 1000 : 0;
    for (const { use } of this.lifts.values()) use.rider = undefined;
    this.stirNext = this.flights.length > 0;
    this.prepareRoutes(seconds);
    for (const figure of this.figures.values()) this.advanceFigure(figure, seconds, moving);
    for (const { cabin, view } of this.lifts.values()) view.draw(cabin.height);
    if (this.cat && this.catBody) {
      const { patrol } = this.cat;
      const { anchor } = this.catBody;
      patrol.advance(seconds, anchor, !this.stirring && !this.flights.length);
      if (this.callCat(this.cat, anchor)) patrol.advance(0, anchor);
      if (seconds > 0 && this.catSurface && patrol.stopped && this.agentNearCat(anchor)) patrol.wake(anchor);
      this.catBody.surface = this.catSurface;
    }
    for (const crowd of this.crowds) arrangeCrowd(crowd, seconds);
    if (this.cat && this.catBody) this.cat.draw(this.catBody.position);
    this.nextCues.length = 0;
    this.recallTrail.begin(this.palette);
    const follow = this.atHome && !this.walker.active ? this.selection?.agent : undefined;
    // Keep an inspected recall at the top even when other agents are called at the same time.
    const focused = follow ? this.figures.get(follow) : undefined;
    // The close-up of an agent on a break stays on its desk instead of following it out to the garden.
    if (focused && follow) this.drawFigure(follow, focused, time, moving,
      !focused.resting && this.controls.target.distanceToSquared(focused.human.position) < 3.2);
    for (const [id, figure] of this.figures) {
      if (id !== follow) this.drawFigure(id, figure, time, moving, false);
    }
    if (this.dots) {
      for (const { dot, human, agent } of this.figures.values()) {
        if (dot !== undefined) this.dots.place(dot, human.position, human.rotation.y, 1, agent.state === 'working');
      }
      this.dots.flush();
    }
    this.stirring = this.stirNext;
    this.shadows?.flush();
    this.recallTrail.endFrame();
    const previous = this.recallCues;
    if (this.nextCues.length !== previous.length || this.nextCues.some((cue, index) => {
      const was = previous[index];
      return cue.id !== was?.id || cue.phase !== was.phase || cue.task !== was.task;
    })) {
      this.recallCues = [...this.nextCues];
      this.onRecalls?.(this.recallCues);
    }
    for (let i = this.flights.length - 1; i >= 0; i--) {
      const flight = this.flights[i]!;
      const progress = (now - flight.start) / flight.duration;
      flight.model.visible = progress >= 0 && progress < 1;
      if (progress < 0) continue;
      if (progress >= 1) {
        this.flights.splice(i, 1);
        continue;
      }
      flight.path.getPoint(progress, flight.model.position);
      flight.path.getTangent(progress, this.direction);
      if (flight.kind === 'capsule') {
        flight.model.quaternion.setFromUnitVectors(this.nose, this.direction);
      } else {
        flight.model.rotation.y = Math.atan2(-this.direction.x, -this.direction.z);
        flight.model.rotation.z = Math.sin(progress * Math.PI * 2) * 0.26;
      }
    }
  }

  /** The garden spots already held in a figure's court (its building's lift is the building's own). */
  private heldStops(figure: Figure) {
    const taken: number[] = [];
    for (const other of this.figures.values()) {
      if (other !== figure && other.lift === figure.lift && other.gardens.court === figure.gardens.court && other.trip.stop !== undefined) {
        taken.push(other.trip.stop);
      }
    }
    return taken;
  }

  /** Whether a shadow caster that moves (a figure, a lift's cabin, a flight) moved enough since the last shadow pass. The cat casts no
   *  shadow-map shadow (t-6425): its contact shadow follows it. */
  private castersMoved(now: number) {
    const marks = this.shadowMarks;
    marks.begin();
    for (const [id, { human }] of this.figures) marks.note(id, human.position.x, human.position.y, human.position.z, human.rotation.y);
    for (const { cabin, shadowKey } of this.lifts.values()) marks.note(shadowKey, 0, cabin.height, 0);
    for (const flight of this.flights) if (flight.model.visible) marks.touch();
    return marks.due(now);
  }

  /** t-6313 step 5b: the cat goes to the agent who needs you, stays with it while it still does, then goes back to its round.
   *  Under reduced motion it is there at once. True when it set off, so the caller places it. */
  private callCat(cat: NonNullable<OfficeScene['cat']>, anchor: Vector3) {
    const { patrol, route } = cat;
    const called = patrol.called;
    let wanted: Figure | undefined;
    for (const figure of this.figures.values()) {
      if (!figure.catSeat || !figure.live || figure.agent.state !== 'needs-you') continue;
      if (figure.agent.id === called) {
        wanted = figure;
        break;
      }
      wanted ??= figure;
    }
    const instant = this.reduced.matches;
    if (wanted) {
      const { spot, face } = wanted.catSeat!;
      if (spot === this.catMissed || patrol.calledTo(wanted.agent.id, spot)) return false;
      const path = catPath(route, anchor, spot);
      if (!path) {
        this.catMissed = spot;
        return false;
      }
      patrol.call(wanted.agent.id, path, face, instant);
      return true;
    }
    if (called === undefined) return false;
    const resume = circuitDistanceNear(route, anchor);
    const back = catPath(route, anchor, placeOnRoute(route, resume, new Vector3()));
    patrol.release(back ?? measureRoute([anchor.clone()]), resume, instant || !back);
    return true;
  }

  private agentNearCat(anchor: Vector3) {
    for (const figure of this.figures.values()) {
      const other = figure.crowd.anchor;
      if (Math.abs(other.y - anchor.y) > 0.35) continue;
      const dx = other.x - anchor.x;
      const dz = other.z - anchor.z;
      if (dx * dx + dz * dz < 1.08 * 1.08) return true;
    }
    return false;
  }

  private prepareRoutes(seconds: number) {
    this.activeBoards.clear();
    this.nextBoardVisitors.clear();
    for (const figure of this.figures.values()) {
      if (inLift(figure.gardens, figure.trip) && !figure.lift.rider) {
        figure.lift.rider = figure.trip;
        const top = liftRideHeight(figure.gardens.lift, figure.trip.commute);
        if (top !== undefined && figure.lift.cabin) figure.lift.cabin.height = top;
      }
      if (figure.visitSeconds !== undefined) {
        figure.visitSeconds += seconds;
        if (figure.visitSeconds < figure.boardWalkSeconds * 2 + BOARD_DWELL) {
          this.activeBoards.add(figure.board);
          figure.resting = false;
          continue;
        }
        figure.visitSeconds = undefined;
      }
      const pending = figure.pendingVisit;
      figure.resting = figure.gardens.commute.length > 0 && onBreak(figure.agent, figure.live) && !pending;
      if (!pending || figure.trip.commute > 0) continue;
      const next = this.nextBoardVisitors.get(figure.board)?.pendingVisit;
      if (!next || pending.queuedAt < next.queuedAt) this.nextBoardVisitors.set(figure.board, figure);
    }
  }

  private advanceFigure(figure: Figure, seconds: number, moving: boolean) {
    const { home, live, gardens, crowd } = figure;
    const resting = figure.resting;
    figure.atBoard = false;
    figure.boardDistance = 0;
    crowd.surface = undefined;
    if (!resting) figure.trip.stop = undefined;
    if (moving && live) {
      // t-6313 step 5: a resting agent walks out and stands at a spot of its court's loop, not strolling on for good.
      if (resting && figure.trip.stop === undefined && figure.trip.commute >= gardens.commute.length) {
        figure.trip.stop = gardenStop(gardens, figure.trip, figure.gardenSlots, this.heldStops(figure));
      }
      if (resting || figure.trip.commute > 0) moveInGarden(gardens, figure.trip, resting, seconds, figure.lift);
    } else if (!inLift(gardens, figure.trip)) {
      figure.trip = settledTrip(gardenPosition(gardens, resting, figure.gardenSlot, figure.gardenSlots));
    }
    if (figure.trip.commute > 0) {
      placeInGarden(gardens, figure.trip, crowd.anchor);
      if (!inLift(gardens, figure.trip)) {
        if (crowd.anchor.y === GARDEN_Y) crowd.surface = figure.gardenSurface;
        else if (crowd.anchor.y === home.y) crowd.surface = figure.floorSurface;
      }
      return;
    }
    crowd.anchor.copy(home);
    if (moving && figure.pendingVisit && figure.visitSeconds === undefined &&
        !this.activeBoards.has(figure.board) && this.nextBoardVisitors.get(figure.board) === figure) {
      figure.task = figure.pendingVisit.title;
      figure.pendingVisit = undefined;
      if (figure.boardWalkSeconds > 0) {
        figure.visitSeconds = 0;
        this.activeBoards.add(figure.board);
      }
    }
    if (figure.visitSeconds === undefined || !moving) return;
    const elapsed = figure.visitSeconds;
    const walk = figure.boardWalkSeconds;
    figure.atBoard = elapsed >= walk && elapsed <= walk + BOARD_DWELL;
    figure.boardDistance = figure.atBoard ? gardens.board.length : Math.max(0, Math.min(elapsed, 2 * walk + BOARD_DWELL - elapsed) * BOARD_SPEED);
    placeOnBoardWalk(gardens, figure.boardDistance, crowd.anchor);
    if (!figure.atBoard) crowd.surface = figure.floorSurface;
  }

  private drawFigure(id: string, figure: Figure, time: number, moving: boolean, follow: boolean) {
    const { home, human, agent, live, marker, resting } = figure;
    this.previousActorPosition.copy(human.position);
    human.position.copy(figure.crowd.position);
    // t-6313 step 5: what keeps the office stirring. A figure on its way, typing, the needs-you mark, a board visit, the halo; an
    // idle agent's sway at its desk and a finished one's turn are still.
    const { trip, gardens } = figure;
    // On its way by where it is on its trip, not by its step: a lift ride or a wait for the lift moves nothing across the ground,
    // and the walk's bob moves it every frame.
    const underway = live && gardens.commute.length > 0 && (resting
      ? trip.commute < gardens.commute.length || trip.stop === undefined || aheadOnLoop(gardens, trip.loop, trip.stop) > 0.0001
      : trip.commute > 0);
    const stepX = human.position.x - this.previousActorPosition.x;
    const stepZ = human.position.z - this.previousActorPosition.z;
    if (moving && (underway || stepX * stepX + stepZ * stepZ > 0.000001 || figure.halo.visible ||
        figure.visitSeconds !== undefined || figure.pendingVisit !== undefined ||
        (live && (agent.state === 'working' || agent.state === 'needs-you')))) this.stirNext = true;
    human.rotation.set(0, 0, 0);
    let pose: AvatarPose = 'rest';
    const routeY = human.position.y;
    let phase = 0;
    if (figure.trip.commute > 0) {
      const stride = this.turnWalker(figure, time, resting ? 6 : 14);
      if (stride !== undefined) { pose = 'stride'; phase = stride; }
      if (moving && !resting) {
        this.addRecall(id, 'returning', figure, figure.pendingVisit?.title);
      }
    } else {
      if (moving && figure.visitSeconds !== undefined) {
        const stride = this.turnWalker(figure, time, 14);
        if (figure.atBoard) {
          human.rotation.y = 0;
          pose = 'board';
          phase = time;
          this.addRecall(id, 'board', figure, figure.task);
        } else {
          if (stride !== undefined) { pose = 'stride'; phase = stride; }
          if (figure.visitSeconds < figure.boardWalkSeconds) this.addRecall(id, 'to-board', figure, figure.task, figure.boardDistance);
        }
      } else if (live && agent.state === 'idle') {
        // t-6313 step 11 (Gap 17): stalled, idle with a task in progress, has its hands off the keyboard and its head down, still.
        human.rotation.x = stalled(agent, live) ? STALL_LEAN : Math.sin(time * 1.7) * 0.026;
      } else if (live && agent.state === 'working') {
        if (figure.pose) {
          pose = 'work';
          human.rotation.x = WORK_LEAN;
          phase = moving ? time + figure.seat * 0.17 : 0;
        } else {
          human.rotation.x = WORK_LEAN + (moving ? Math.sin(time * 8 + home.x) * 0.02 : 0);
        }
      } else if (live && agent.state === 'finished') {
        // t-6313 step 11: on finishing it stands and stretches once, then turns from the desk; its screen shows the tick.
        if (moving && figure.stretchAt !== undefined) {
          if (figure.stretchAt < 0) figure.stretchAt = time;
          const progress = (time - figure.stretchAt) / STRETCH_SECONDS;
          if (progress < 1) {
            pose = 'stretch';
            phase = Math.max(progress, 0.0001);
            this.stirNext = true;
          } else {
            figure.stretchAt = undefined;
          }
        } else {
          figure.stretchAt = undefined;
        }
        if (pose !== 'stretch') human.rotation.y = 0.65;
      }
    }
    const sole = figure.pose?.(pose, phase);
    const shaft = figure.gardens.lift;
    const distance = figure.trip.commute;
    const platform = figure.lift.rider === figure.trip ? liftRideHeight(shaft, distance) : undefined;
    const landing = shaft && distance >= shaft.landingAt && distance < shaft.boardAt ? shaft.upper : undefined;
    const support = platform ?? landing ?? (distance > 0 && routeY === GARDEN_Y ? GARDEN_Y : undefined);
    if (support !== undefined) human.position.y = support - (sole ?? figure.restSole);
    if (figure.shadow) {
      const { x, z } = human.position;
      const { index, surface } = figure.shadow;
      this.shadows?.place(index, x, routeY, z, surface);
    }
    marker.position.y = live && agent.state === 'needs-you' ? Math.sin(time * 3) * 0.13 : 0;
    // The halo breathes and turns only while motion is allowed; paused or reduced motion keeps it still.
    if (figure.halo.visible) {
      figure.halo.scale.setScalar(moving ? 1 + Math.sin(time * 3.1 + figure.seat) * 0.07 : 1);
      figure.halo.rotation.z = moving ? time * 0.55 + figure.seat : 0;
    }
    // Keep an idle agent's desk identifiable at floor scale and in its close-up. A traced delivery
    // follows the figure, as do the labels of agents returning to work.
    const deskLabel = resting && this.selection?.floor && !this.route;
    const labelAt = deskLabel ? home : human.position;
    const labelHeight = this.selection?.agent === id ? 2.0 : figure.labelHeight;
    const tag = this.agentLabels.get(id);
    tag?.set(labelAt.x, labelAt.y + labelHeight, labelAt.z + 0.2);
    if (tag) {
      // Away from its desk by more than about a desk's width: the leader goes to the figure.
      const away = deskLabel && (human.position.x - home.x) ** 2 + (human.position.z - home.z) ** 2 > 1.2;
      if (away) {
        let head = this.labelFollowers.get(tag);
        if (!head) { head = new Vector3(); this.labelFollowers.set(tag, head); }
        head.set(human.position.x, human.position.y + 1.1, human.position.z);
      } else if (this.labelFollowers.size) this.labelFollowers.delete(tag);
    }
    if (follow) {
      this.before.subVectors(human.position, this.previousActorPosition);
      this.camera.position.add(this.before);
      this.controls.target.add(this.before);
    }
  }

  private turnWalker(figure: Figure, time: number, pace: number) {
    const { human } = figure;
    const dx = human.position.x - this.previousActorPosition.x;
    const dz = human.position.z - this.previousActorPosition.z;
    const traveled = dx * dx + dz * dz;
    if (time && traveled > 0.00000001) {
      figure.heading = Math.atan2(-dx, -dz);
      human.rotation.y = figure.heading;
      if (figure.pose) {
        figure.stride = (figure.stride + Math.sqrt(traveled) / 0.81) % 1;
        human.position.y += Math.abs(Math.cos(figure.stride * Math.PI * 2)) * 0.024;
        return figure.stride;
      }
      human.position.y += Math.abs(Math.sin(time * pace + figure.seat)) * 0.062;
    }
    human.rotation.y = figure.heading;
    return undefined;
  }

  private addRecall(id: string, phase: RecallCue['phase'], figure: Figure, task?: string, boardDistance?: number) {
    if (this.nextCues.length >= RECALL_LIMIT) return;
    this.nextCues.push({ id, phase, task });
    if (!this.route && !this.walker.active && phase !== 'board') this.recallTrail.add(figure.gardens, figure.trip, boardDistance);
  }

  /** t-5495: a frame's rect on the stage (CSS px): the eight corners projected, one reused vector. */
  private screenRect(frame: Box3): Rect {
    const rect = { l: Infinity, t: Infinity, r: -Infinity, b: -Infinity };
    for (let i = 0; i < 8; i++) {
      this.corner.set(i & 1 ? frame.max.x : frame.min.x, i & 2 ? frame.max.y : frame.min.y, i & 4 ? frame.max.z : frame.min.z).project(this.camera);
      const x = (this.corner.x + 1) * this.width / 2;
      const y = (1 - this.corner.y) * this.height / 2;
      rect.l = Math.min(rect.l, x); rect.r = Math.max(rect.r, x); rect.t = Math.min(rect.t, y); rect.b = Math.max(rect.b, y);
    }
    return rect;
  }

  private placeLabels() {
    const shown: { element: HTMLElement; x: number; y: number; ax: number; ay: number; w: number; h: number; body?: Rect }[] = [];
    let more: HTMLElement | undefined;
    // Writes and reads apart, so a frame never forces a layout: where each label goes and whether it shows first; sizes are read only
    // for a label not measured since the last rebuild (once, all together), then the transforms are written.
    for (const element of this.overlay.children) {
      if (!(element instanceof HTMLElement)) continue;
      // t-2951: the "+N" of a capped floor goes under the stack of names it stands for, placed after them.
      if (element.dataset.more !== undefined) { more = element; continue; }
      const at = this.labels.get(element.dataset.point ?? '');
      if (at) this.point.copy(at).project(this.camera);
      const inside = !!at && Math.abs(this.point.x) < 0.96 && Math.abs(this.point.y) < 0.94 && Math.abs(this.point.z) < 1;
      if (element.hidden === inside) element.hidden = !inside;
      if (inside) {
        const x = (this.point.x + 1) * this.width / 2;
        const y = (1 - this.point.y) * this.height / 2;
        const entry: (typeof shown)[number] = { element, x, y, ax: x, ay: y, w: 0, h: 0 };
        // t-5495: a building's tags (its name, its needs-you chip) go off the building's rect on the stage; the leader starts at its roof.
        const frame = this.labelBodies.get(element.dataset.point ?? '');
        if (frame) { entry.body = this.screenRect(frame); entry.ay = entry.body.t; }
        // A resting agent away from its desk: its leader starts at the figure, not at the empty desk.
        const head = at && this.labelFollowers.get(at);
        if (head) {
          this.point.copy(head).project(this.camera);
          if (Math.abs(this.point.z) < 1) { entry.ax = (this.point.x + 1) * this.width / 2; entry.ay = (1 - this.point.y) * this.height / 2; }
        }
        shown.push(entry);
      }
    }
    if (more) {
      // Shown (and so measured) whenever a name of the floor is.
      const any = shown.some((label) => label.element.classList.contains('office-agent-tag'));
      if (more.hidden === any) more.hidden = !any;
      if (any) shown.push({ element: more, x: -1, y: -1, ax: -1, ay: -1, w: 0, h: 0 });
    }
    for (const label of shown) {
      const sig = label.element.dataset.sig ?? '';
      let size = this.labelSizes.get(label.element);
      if (!size || size[2] !== sig) { size = [label.element.offsetWidth, label.element.offsetHeight, sig]; this.labelSizes.set(label.element, size); }
      [label.w, label.h] = size;
    }
    // t-634 F1: on a full floor the desk labels overlapped. Nearest to the bottom first; a label that would cover one already placed
    // moves up just past it (a few steps at most), so every name stays readable.
    shown.sort((a, b) => b.y - a.y);
    const placed: typeof shown = [];
    const room = { top: this.insets.labelTop, bottom: this.height - this.insets.bottom, left: 0, right: this.width };
    for (const label of shown) {
      if (label.element === more) {
        // Under the lowest name, centred on it; hidden when no name shows.
        const lowest = placed.reduce<(typeof placed)[number] | undefined>((low, o) =>
          (o.w > 0 && o.element.classList.contains('office-agent-tag') && (!low || o.y > low.y) ? o : low), undefined);
        if (!lowest) continue;
        // t-3145: where it is free of the tags placed already and above the controls at the bottom (a narrow stage's): under the name,
        // else beside it (right, then left); under it when none is.
        const below = lowest.y + (lowest.h + label.h) / 2 + 4;
        const limit = this.height - this.insets.bottom - label.h / 2 - 4;
        let free = false;
        for (let k = 0; k < 3 && !free; k++) {
          label.x = k === 1 ? lowest.x + (lowest.w + label.w) / 2 + 4 : k === 2 ? lowest.x - (lowest.w + label.w) / 2 - 4 : lowest.x;
          label.y = k === 0 ? below : lowest.y;
          if (label.y > limit || label.x - label.w / 2 < 4 || label.x + label.w / 2 > this.width - 4) continue;
          free = !placed.some((o) => meets(o, label));
        }
        if (!free) { label.x = lowest.x; label.y = below; }
        label.ax = label.x;
        label.ay = label.y;
      }
      if (label.body && label.w > 0) {
        const at = placeOffBody(label, label.body, label.x, room, placed);
        label.x = at.x;
        label.y = at.y;
        // Right over its building it needs no leader; moved up past another tag or beside the building, one runs from the roof.
        if (at.near) { label.ax = at.x; label.ay = at.y; }
        placed.push(label);
        label.element.style.transform = `translate(${label.x.toFixed(1)}px,${label.y.toFixed(1)}px) translate(-50%, -50%)`;
        continue;
      }
      // t-3145: a name whose place is under a narrow stage's controls starts just above them; the steps below keep it off the others.
      if (label.w > 0 && label.element !== more && this.insets.bottom > 0) label.y = Math.min(label.y, this.height - this.insets.bottom - label.h / 2 - 4);
      for (let step = 0; step < 8 && label.w > 0 && label.element !== more; step++) {
        const hit = placed.find((o) => meets(o, label));
        if (!hit) break;
        label.y = hit.y - (hit.h + label.h) / 2 - LABEL_GAP;
      }
      // A label stays whole inside the viewport, so a close-up's tag never hangs off an edge (its leader still finds the anchor).
      if (label.w > 0) {
        label.x = Math.min(Math.max(label.x, label.w / 2 + 4), Math.max(label.w / 2 + 4, this.width - label.w / 2 - 4));
        // t-3145: and below the stage's top bar where it covers the canvas (a narrow stage; 0 elsewhere).
        const top = this.insets.top + label.h / 2 + 4;
        const clamped = label.y < top;
        // The controls at the bottom cover the canvas there too (a narrow stage; 0 elsewhere): a tag stays above them.
        const bottom = Math.max(top, this.height - this.insets.bottom - label.h / 2 - 4);
        label.y = Math.min(Math.max(label.y, top), bottom);
        // Held down at the top, it may land on a label placed already: then it goes beside that one (right, else left) where it fits,
        // else just under it, and on under the next one it meets (a few steps at most), not over it.
        for (let step = 0; clamped && step < 8; step++) {
          const hit = placed.find((o) => meets(o, label));
          if (!hit) break;
          const right = hit.x + (hit.w + label.w) / 2 + LABEL_GAP;
          const left = hit.x - (hit.w + label.w) / 2 - LABEL_GAP;
          if (step === 0 && right + label.w / 2 + 4 <= this.width) label.x = right;
          else if (step === 0 && left - label.w / 2 - 4 >= 0) label.x = left;
          else label.y = Math.min(hit.y + (hit.h + label.h) / 2 + LABEL_GAP, bottom);
        }
      }
      placed.push(label);
      label.element.style.transform = `translate(${label.x.toFixed(1)}px,${label.y.toFixed(1)}px) translate(-50%, -50%)`;
    }
    const segments: string[] = [];
    const anchors: string[] = [];
    for (const label of placed) {
      if (label.w <= 0 || (Math.abs(label.y - label.ay) < 3 && Math.abs(label.x - label.ax) < 3)) continue;
      const ax = label.ax.toFixed(1);
      const ay = label.ay.toFixed(1);
      segments.push(`M${ax} ${ay}L${label.x.toFixed(1)} ${(label.y + label.h / 2).toFixed(1)}`);
      anchors.push(`M${(label.ax - 3.5).toFixed(1)} ${ay}a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0 -7 0`);
    }
    const d = segments.join('');
    if (this.leaderPath && d !== this.leaderD) {
      this.leaderPath.setAttribute('d', d);
      this.leaderD = d;
    }
    const ad = anchors.join('');
    if (this.anchorPath && ad !== this.anchorD) {
      this.anchorPath.setAttribute('d', ad);
      this.anchorD = ad;
    }
  }

  dispose() {
    this.floorPulse.clear();
    cancelAnimationFrame(this.raf);
    this.resize.disconnect();
    this.stopFonts();
    this.intersection.disconnect();
    this.theme.disconnect();
    this.reduced.removeEventListener('change', this.motionChanged);
    document.removeEventListener('visibilitychange', this.visibility);
    this.controls.dispose();
    this.walker.dispose();
    this.clearRoute();
    for (const figure of this.figures.values()) figure.dispose();
    this.blocks.dispose();
    this.recallTrail.dispose();
    this.envRT?.dispose();
    this.scene.environment = null;
    this.leaderPath?.parentElement?.remove();
    this.leaderPath = undefined;
    this.anchorPath = undefined;
    this.oak.dispose();
    this.renderer.domElement.removeEventListener('webglcontextlost', this.onUnavailable);
    this.renderer.domElement.removeEventListener('pointerdown', this.beginPick);
    this.renderer.domElement.removeEventListener('pointermove', this.movePick);
    this.renderer.domElement.removeEventListener('pointerup', this.pick);
    this.renderer.domElement.removeEventListener('pointercancel', this.cancelPick);
    this.renderer.domElement.removeEventListener('contextmenu', this.agentMenu);
    this.renderer.domElement.removeEventListener('keydown', this.cameraKeyMoved);
    this.renderer.domElement.removeEventListener('keydown', this.cameraKeyZoomed);
    this.renderer.dispose();
    releaseContext(this.renderer.getContext() as WebGL2RenderingContext, () => this.renderer.forceContextLoss());
    this.renderer.domElement.remove();
  }
}
