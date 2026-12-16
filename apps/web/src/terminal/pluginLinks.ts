// ADR-0114 D1–D5. Terminal text enters this code only when the link provider asks for the hovered physical row.
import type { IBuffer, IBufferLine, IBufferRange, ILink, ILinkProvider } from '@xterm/xterm';
import { createContext } from 'react';
import { type CompiledLinkPattern, compileLinkPattern, matchLinkPatterns, MAX_LINK_LINE, MAX_LINK_PATTERNS } from '../plugins/linkPattern';
import type { CheckedPlugin, PluginLinkDecl } from '../plugins/package';
import type { PluginState } from '../plugins/store';
import { linkFrameRevision, linkFrameStopped } from '../plugins/linkDelivery';
import { pluginPresentation, presentationOrder } from '../plugins/presentation';

interface Pattern {
  readonly plugin: CheckedPlugin;
  readonly declaration: PluginLinkDecl;
  readonly compiled: CompiledLinkPattern;
}

export interface TerminalPluginLink {
  readonly plugin: CheckedPlugin;
  readonly pluginId: string;
  readonly pluginName: string;
  readonly patternId: string;
  readonly panel: string;
  readonly label: string;
  readonly text: string;
  readonly range: IBufferRange;
}

export type OpenTerminalPluginLink = (link: TerminalPluginLink) => 'busy' | 'no-room' | 'unavailable' | undefined;
export const TerminalPluginLinkContext = createContext<OpenTerminalPluginLink | undefined>(undefined);

const cache = new WeakMap<PluginState, {
  order: readonly string[];
  stopped: number;
  patterns: Pattern[];
  compiled: CompiledLinkPattern[];
}>();

function grantedPatterns(state: PluginState) {
  const { order } = pluginPresentation.state();
  const stopped = linkFrameRevision();
  const known = cache.get(state);
  if (known?.order === order && known.stopped === stopped) return known;
  const patterns: Pattern[] = [];
  if (state.ready && !state.safe) {
    for (const { plugin, state: grantState, granted } of presentationOrder(state.plugins, order, (p) => p.plugin.manifest.id)) {
      const { manifest } = plugin;
      if (grantState !== 'ready' || !granted.includes('links.handle') || linkFrameStopped(plugin)) continue;
      for (const declaration of manifest.links ?? []) {
        const compiled = compileLinkPattern(declaration.pattern);
        if (compiled) patterns.push({ plugin, declaration, compiled });
        if (patterns.length === MAX_LINK_PATTERNS) break;
      }
      if (patterns.length === MAX_LINK_PATTERNS) break;
    }
  }
  const value = { order, stopped, patterns, compiled: patterns.map(({ compiled }) => compiled) };
  cache.set(state, value);
  return value;
}

type RowBuffer = Pick<IBuffer, 'getLine' | 'getNullCell'>;

// xterm uses one-based inclusive cell coordinates. An offset strictly inside a combined cell is not a link boundary.
function boundaries(buffer: RowBuffer, line: IBufferLine, textLength: number) {
  const starts = new Uint32Array(textLength);
  const ends = new Uint32Array(textLength + 1);
  const spare = buffer.getNullCell();
  let offset = 0;
  for (let column = 0; column < line.length && offset < textLength; column++) {
    const cell = line.getCell(column, spare);
    const width = cell?.getWidth() ?? 0;
    if (!cell || !width) continue;
    starts[offset] = column + 1;
    offset += cell.getChars().length || 1;
    ends[offset] = column + width;
  }
  return { starts, ends };
}

export function readPluginLinks(
  buffer: RowBuffer, row: number, column: number, state: PluginState, visible: boolean,
): TerminalPluginLink[] | undefined {
  if (!visible || column < 1 || row < 1) return [];
  const { patterns, compiled } = grantedPatterns(state);
  if (!patterns.length) return [];
  const line = buffer.getLine(row - 1);
  if (!line) return [];
  // Undefined leaves a provider reply pending. xterm caches replies through later movement on the same row.
  if (!line.getCell(column - 1)?.getChars().trim()) return undefined;
  const text = line.translateToString(true);
  if (text.length > MAX_LINK_LINE) return [];
  const matches = matchLinkPatterns(text, compiled);
  if (!matches.length) return [];

  const { starts, ends } = boundaries(buffer, line, text.length);
  const links: TerminalPluginLink[] = [];
  let previousEnd = 0;
  for (const { start, end, pattern } of matches) {
    const from = starts[start]!;
    const through = ends[end]!;
    if (from <= previousEnd || through < from) continue;
    const { plugin, declaration } = patterns[pattern]!;
    links.push({
      plugin, pluginId: plugin.manifest.id, pluginName: plugin.manifest.name, patternId: declaration.id, panel: declaration.panel, label: declaration.label,
      text: text.slice(start, end), range: { start: { x: from, y: row }, end: { x: through, y: row } },
    });
    previousEnd = through;
  }
  return links;
}

export function linkGranted(state: PluginState, link: TerminalPluginLink): boolean {
  return state.ready && !state.safe && !linkFrameStopped(link.plugin) && state.plugins.some((entry) =>
    entry.plugin === link.plugin && entry.state === 'ready' && entry.granted.includes('links.handle'));
}

export interface PluginLinkHost {
  state(): PluginState;
  show(link: TerminalPluginLink | undefined): void;
  open(link: TerminalPluginLink): void;
}

/** One provider per pane, registered after xterm's OSC 8 and HTTP(S) providers. */
export function pluginLinkProvider(buffer: () => IBuffer, host: PluginLinkHost, visible: () => boolean) {
  let row = 0;
  let column = 0;
  let moving = false;
  let shown: TerminalPluginLink | undefined;
  let pending: { row: number; reply: (links: ILink[] | undefined) => void } | undefined;

  function enabled() {
    const { ready, safe, plugins } = host.state();
    return visible() && ready && !safe && plugins.some((p) =>
      p.state === 'ready' && p.granted.includes('links.handle') && !linkFrameStopped(p.plugin));
  }

  function show(link: TerminalPluginLink | undefined) {
    if (shown === link) return;
    shown = link;
    host.show(link);
  }

  function links(at: number): ILink[] | undefined {
    const matches = readPluginLinks(buffer(), at, column, host.state(), visible() && row === at);
    if (!matches) return undefined;
    const result: ILink[] = [];
    for (const match of matches) {
      // A one-cell range lets xterm re-evaluate native link priority even when a plugin match partially overlaps an HTTP link.
      // A single xterm range over the full match would remain active as the pointer moved into the overlap.
      for (let x = match.range.start.x; x <= match.range.end.x; x++) {
        const pos = { x, y: at };
        const current = () => visible() && row === at && column === x && linkGranted(host.state(), match);
        result.push({
          text: match.text, range: { start: pos, end: pos }, decorations: { pointerCursor: false, underline: false },
          hover: () => { if (current()) show(match); },
          leave: () => show(undefined),
          activate: (event) => {
            if (!event.isTrusted || event.button !== 0 || !current()) return;
            const { start, end } = match.range;
            if (buffer().getLine(at - 1)?.translateToString(false, start.x - 1, end.x) === match.text) host.open(match);
          },
        });
      }
    }
    return result;
  }

  const provider: ILinkProvider = {
    provideLinks(at, reply) {
      // xterm may re-request its active row when new bytes render. Wait for pointer movement before reading terminal text.
      if (!moving) {
        if (row === at && enabled()) {
          pending = { row: at, reply };
        } else {
          pending = undefined;
          reply(undefined);
        }
        return;
      }
      const result = links(at);
      if (result === undefined) pending = { row: at, reply };
      else { pending = undefined; reply(result.length ? result : undefined); }
    },
  };
  return {
    provider,
    enabled,
    move(nextRow: number, nextColumn: number) {
      row = nextRow;
      column = nextColumn;
      moving = true;
      if (shown && !linkGranted(host.state(), shown)) show(undefined);
      if (!pending) return;
      if (pending.row !== row) { pending = undefined; return; }
      const result = links(row);
      if (result !== undefined) {
        const { reply } = pending;
        pending = undefined;
        reply(result.length ? result : undefined);
      }
    },
    endMove() { moving = false; },
    leave() { row = 0; column = 0; moving = false; pending = undefined; show(undefined); },
  };
}
