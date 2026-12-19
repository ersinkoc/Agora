// Vendors the icons the window uses as plain element data. No runtime package (t-3703).
//  - Lucide (ISC, https://lucide.dev) into apps/web/src/components/iconSet.ts, the `lines` set.
//  - Tabler outline icons (MIT, https://tabler.io/icons) into apps/web/src/components/iconSetRounded.ts, the `rounded` set (ADR-0113,
//    t-6699): one glyph for each name below, on the same 24-unit grid and 2-unit round stroke.
// Run by hand when an icon is added: node scripts/vendor-icons.mjs <lucide-react package folder> [<@tabler/icons package folder>]
// (the Tabler folder alone: node scripts/vendor-icons.mjs --tabler-only <folder>). The source versions go in each generated file's first line.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Our name → the Lucide icon drawn for it.
const MAP = {
  plus: 'plus', close: 'x', chevron: 'chevron-right', folder: 'folder', terminal: 'square-terminal', files: 'file-text', history: 'history',
  maximize: 'maximize', single: 'square', grid: 'columns-2', panelLeft: 'panel-left', panelRight: 'panel-right', search: 'search',
  branch: 'git-branch', machine: 'monitor', monitor: 'app-window', moon: 'moon', sun: 'sun', copy: 'copy', play: 'play', shieldOff: 'shield-off',
  lock: 'lock', bolt: 'zap', splitRight: 'columns-2', splitDown: 'rows-2', restore: 'minimize-2', layout: 'layout-dashboard', more: 'ellipsis',
  pencil: 'pencil', globe: 'globe', trash: 'trash-2', move: 'arrow-right', think: 'lightbulb', step: 'circle-dot', home: 'house', agents: 'bot',
  office: 'building-2', bell: 'bell', volume: 'volume-2', diff: 'file-diff', board: 'square-kanban', chat: 'message-square', warn: 'triangle-alert',
  check: 'check', gauge: 'chart-column', upload: 'upload', download: 'download', code: 'file-code', image: 'image', chevronDown: 'chevron-down',
  arrowUp: 'arrow-up', settings: 'settings', map: 'map', stack: 'server', shared: 'users', key: 'key-round', keyboard: 'keyboard',
  palette: 'palette', phone: 'smartphone', clock: 'clock', puzzle: 'puzzle',
  // t-6005: a flow's steps (ADR-0169).
  flow: 'workflow', take: 'arrow-down-to-line', person: 'user-round', wentBack: 'undo-2', stopCircle: 'circle-stop', split: 'split',
  // t-6175: the flow editor's handle for dragging a step.
  grip: 'grip-vertical',
  // The start window: an agent kept at the top of its list, and what a choice means.
  pin: 'pin', info: 'info', refresh: 'refresh-cw',
  // t-11062: the role marks (visual-language.md "Agent identity"): the leader's crown, a reviewer's shield, communications' megaphone,
  // and a helper started by another agent.
  crown: 'crown', reviewMark: 'shield-check', megaphone: 'megaphone', helper: 'corner-down-right',
  // t-11646: the agent cards' design chooser, apart from the theme's palette.
  idCard: 'id-card',
};

// Our name → the Tabler outline icon drawn for it (`rounded`); the first of the names that exists in the package.
const TABLER = {
  plus: ['plus'], close: ['x'], chevron: ['chevron-right'], folder: ['folder'], terminal: ['terminal-2'], files: ['file-text'], history: ['history'],
  maximize: ['maximize'], single: ['square'], grid: ['layout-columns'], panelLeft: ['layout-sidebar'], panelRight: ['layout-sidebar-right'],
  search: ['search'], branch: ['git-branch'], machine: ['device-desktop'], monitor: ['app-window'], moon: ['moon'], sun: ['sun'], copy: ['copy'],
  play: ['player-play'], shieldOff: ['shield-off'], lock: ['lock'], bolt: ['bolt'], splitRight: ['layout-columns'], splitDown: ['layout-rows'],
  restore: ['arrows-minimize'], layout: ['layout-dashboard'], more: ['dots'], pencil: ['pencil'], globe: ['world'], trash: ['trash'], move: ['arrow-right'],
  think: ['bulb'], step: ['circle-dot'], home: ['home'], agents: ['robot'], office: ['building'], bell: ['bell'], volume: ['volume'],
  diff: ['file-diff'], board: ['layout-kanban'], chat: ['message'], warn: ['alert-triangle'], check: ['check'], gauge: ['chart-bar'],
  upload: ['upload'], download: ['download'], code: ['file-code'], image: ['photo'], chevronDown: ['chevron-down'], arrowUp: ['arrow-up'],
  settings: ['settings'], map: ['map'], stack: ['server'], shared: ['users'], key: ['key'], keyboard: ['keyboard'], palette: ['palette'],
  phone: ['device-mobile'], clock: ['clock'], puzzle: ['puzzle'],
  flow: ['schema'], take: ['arrow-bar-down'], person: ['user'], wentBack: ['arrow-back-up'], stopCircle: ['player-stop'],
  split: ['arrows-split'], grip: ['grip-vertical'],
  pin: ['pin'], info: ['info-circle'], refresh: ['refresh'],
  crown: ['crown'], reviewMark: ['shield-check'], megaphone: ['speakerphone'], helper: ['corner-down-right'],
  idCard: ['id'],
};

const ELEMENTS = ['path', 'circle', 'rect', 'line', 'polyline', 'polygon', 'ellipse'];
const readTabler = (pkg, names) => {
  const file = names.map((n) => join(pkg, 'icons/outline', `${n}.svg`)).find((f) => existsSync(f));
  if (!file) throw new Error(`no Tabler icon among ${names.join(', ')}`);
  const svg = readFileSync(file, 'utf8');
  const node = [];
  for (const [, tag, attrText] of svg.matchAll(/<(path|circle|rect|line|polyline|polygon|ellipse)\b([^>]*?)\/?>/g)) {
    if (!ELEMENTS.includes(tag)) throw new Error(`${file}: <${tag}>`);
    const attrs = {};
    for (const [, k, v] of attrText.matchAll(/([a-z-]+)="([^"]*)"/g)) attrs[k] = /^-?\d+(\.\d+)?$/.test(v) ? Number(v) : v;
    // The first path of every file is the invisible 24-unit box (`stroke="none"`): not drawn.
    if (attrs.stroke === 'none') continue;
    if (attrs.stroke !== undefined || attrs.fill === 'currentColor') throw new Error(`${file}: an element that sets its own paint: ${attrText}`);
    delete attrs.fill;
    node.push([tag, attrs]);
  }
  if (!node.length) throw new Error(`${file}: nothing to draw`);
  return node;
};

const args = process.argv.slice(2);
const tablerOnly = args[0] === '--tabler-only';
const [lucidePkg, tablerPkg] = tablerOnly ? [undefined, args[1]] : args;
if (!lucidePkg && !tablerPkg) throw new Error('usage: node scripts/vendor-icons.mjs <lucide-react package folder> [<@tabler/icons package folder>]');
const typeLine = `export type IconNode = readonly (readonly [tag: 'path' | 'circle' | 'rect' | 'line' | 'polyline' | 'polygon' | 'ellipse', attrs: Readonly<Record<string, string | number>>])[];`;

if (lucidePkg) {
  const version = JSON.parse(readFileSync(join(lucidePkg, 'package.json'), 'utf8')).version;
  const out = [];
  for (const [ours, lucide] of Object.entries(MAP)) {
    // An old name is a re-export of the icon's current file: follow it.
    let src = readFileSync(join(lucidePkg, 'dist/esm/icons', `${lucide}.mjs`), 'utf8');
    for (let alias; (alias = /^export \{ default \} from '\.\/([a-z0-9-]+)\.mjs';$/m.exec(src));) src = readFileSync(join(lucidePkg, 'dist/esm/icons', `${alias[1]}.mjs`), 'utf8');
    const m = /const __iconNode = (\[[\s\S]*?\]);\n/.exec(src);
    if (!m) throw new Error(`no icon node in ${lucide}`);
    // The node is a JS literal of [tag, attrs] pairs; drop the React keys.
    const node = Function(`return ${m[1]}`)().map(([tag, attrs]) => { const { key, ...rest } = attrs; return [tag, rest]; });
    out.push(`  ${ours}: ${JSON.stringify(node)}, // ${lucide}`);
  }
  const head = `// Generated by scripts/vendor-icons.mjs from Lucide ${version} (https://lucide.dev, ISC licence; the notice is in
// THIRD_PARTY.md). Do not edit by hand: change the map in the script and run it again.
${typeLine}
export const LUCIDE = {
`;
  writeFileSync(new URL('../apps/web/src/components/iconSet.ts', import.meta.url), `${head}${out.join('\n')}\n} as const satisfies Record<string, IconNode>;\n`);
  console.log(`${out.length} icons from Lucide ${version}`);
}

if (tablerPkg) {
  const version = JSON.parse(readFileSync(join(tablerPkg, 'package.json'), 'utf8')).version;
  if (JSON.stringify(Object.keys(TABLER)) !== JSON.stringify(Object.keys(MAP))) throw new Error('the Tabler map must name the same icons as the Lucide map, in the same order');
  const out = Object.entries(TABLER).map(([ours, names]) => `  ${ours}: ${JSON.stringify(readTabler(tablerPkg, names))}, // ${names.find((n) => existsSync(join(tablerPkg, 'icons/outline', `${n}.svg`)))}`);
  const head = `// Generated by scripts/vendor-icons.mjs from Tabler Icons (outline) ${version} (https://tabler.io/icons, MIT licence; the notice is in
// THIRD_PARTY.md). Do not edit by hand: change the map in the script and run it again. The \`rounded\` set: loaded on demand (iconSets.ts).
import type { IconNode, LUCIDE } from './iconSet';
export const TABLER_ROUNDED = {
`;
  writeFileSync(new URL('../apps/web/src/components/iconSetRounded.ts', import.meta.url), `${head}${out.join('\n')}\n} as const satisfies Record<keyof typeof LUCIDE, IconNode>;\n`);
  console.log(`${out.length} icons from Tabler ${version}`);
}
