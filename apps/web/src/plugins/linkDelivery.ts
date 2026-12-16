import type { CheckedPlugin } from './package';

export interface LinkPayload { readonly text: string; readonly pattern_id: string }
interface Target { readonly plugin: CheckedPlugin; readonly panel: string; readonly pane: string }
interface Waiting { target: Target; payload: LinkPayload; expires: number; timer: ReturnType<typeof setTimeout> }
interface Receiver { target: Target; deliver: (payload: LinkPayload) => void }

const validText = /^[!-~]{1,200}$/;
const LINK_LIFETIME = 5_000;

export function createLinkDelivery() {
  const waiting = new Map<string, Waiting>();
  const frames = new Map<string, Receiver>();

  function clear(id: string) {
    const old = waiting.get(id);
    if (old) clearTimeout(old.timer);
    waiting.delete(id);
  }

  function live(target: Target) {
    const frame = frames.get(target.pane);
    return frame?.target.plugin === target.plugin && frame.target.panel === target.panel ? frame : undefined;
  }

  return {
    discard(plugin: CheckedPlugin) {
      const id = plugin.manifest.id;
      if (waiting.get(id)?.target.plugin === plugin) clear(id);
    },
    offer(target: Target, payload: LinkPayload) {
      if (!validText.test(payload.text) || !target.plugin.manifest.links?.some(({ id, panel }) => id === payload.pattern_id && panel === target.panel)) return;
      const id = target.plugin.manifest.id;
      clear(id);
      const frame = live(target);
      if (frame) { frame.deliver(payload); return; }
      waiting.set(id, { target, payload, expires: performance.now() + LINK_LIFETIME, timer: setTimeout(() => clear(id), LINK_LIFETIME) });
    },
    connect(target: Target, deliver: Receiver['deliver']) {
      const frame = { target, deliver };
      frames.set(target.pane, frame);
      const candidate = waiting.get(target.plugin.manifest.id);
      if (candidate && live(candidate.target) === frame) {
        clear(target.plugin.manifest.id);
        if (performance.now() < candidate.expires) deliver(candidate.payload);
      }
      return () => { if (frames.get(target.pane) === frame) frames.delete(target.pane); };
    },
  };
}

export const pluginLinkDelivery = createLinkDelivery();

const stopped = new WeakMap<CheckedPlugin, Set<string>>();
let stoppedRevision = 0;
export const linkFrameRevision = () => stoppedRevision;
export function linkFrameStopped(plugin: CheckedPlugin): boolean {
  return (stopped.get(plugin)?.size ?? 0) > 0;
}
export function stopFrameLinks(plugin: CheckedPlugin, pane: string): () => void {
  const panes = stopped.get(plugin) ?? new Set<string>();
  stopped.set(plugin, panes);
  panes.add(pane);
  stoppedRevision++;
  return () => { if (panes.delete(pane)) stoppedRevision++; };
}
