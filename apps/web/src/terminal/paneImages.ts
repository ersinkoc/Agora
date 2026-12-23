// Images to an agent's terminal pane (ADR-0199 option A, docs/ux/image-paste.md section 4, t-11708): which panes take a pasted or dropped
// image, and where it goes. The window provides the lookup (it knows the machines and how to send a command); a pane asks it for its agent.
// The upload itself (sniffing, shrinking, chunks) is the lazy `net/attachImage.ts`: nothing of it is in the window's entry.
import { createContext } from 'react';
import type { AgentTileModel } from '../model';
import type { AttachTarget } from '../net/attachImage';
import { machineKey } from '../model';

/** The capability a node offers when it takes `agent.attach` (ADR-0199 decision 1). */
export const AGENT_ATTACH_CAPABILITY = 'agent.attach.v1';
/** ADR-0199 Amendment B: the machine takes a chat message of images with no words. */
export const CHAT_IMAGES_ONLY_CAPABILITY = 'chat.images_only.v1';

/** Where a pane's image goes, and how its path is typed. */
export interface PaneImages extends AttachTarget {
  /** The agent's machine as the window names it, for "Image sent to laptop". */
  machine: string;
  /** The agent's machine runs Windows: its path is quoted for cmd and PowerShell. */
  windows: boolean;
  /** What the kind wants before the path (ADR-0199 decision 5, `image_prefix`); empty for most. */
  prefix: string;
  /** Calls back when the owner gave this machine a grant (a held image is then sent again); returns the unsubscribe. */
  onGranted: (listener: () => void) => () => void;
}

/** Why a pane takes no image, said once in its note line. */
export type PaneImagesOff = 'machine' | 'kind';

export type PaneImagesLookup = (agent: AgentTileModel) => PaneImages | PaneImagesOff | undefined;

/** The window's lookup; undefined (no window, a demo) means no pane takes images and a pasted image does nothing, as before. */
export const PaneImagesContext = createContext<PaneImagesLookup | undefined>(undefined);

export interface PaneMachine { id: string; name: string; os: string; online: boolean; capabilities?: readonly string[] }

/** A kind's `paste_image_prefix` as the window types it (agent-24's rule b): up to 8 of [A-Za-z0-9@#/._-], or none at all. */
export const PREFIX_OK = /^[A-Za-z0-9@#/._-]{1,8}$/;
export const safePrefix = (prefix: string | undefined): string => (prefix && PREFIX_OK.test(prefix) ? prefix : '');

/**
 * Which panes take images: an agent's terminal (a chat agent has none; its composer takes images instead) on a machine that is online and
 * offers `agent.attach.v1`, whose own kind says `path` in the machine's `agent.kinds` answer (`paste` here). The rules (agent-24, from
 * agent-249's read, 2026-12-20): an empty or unknown value is `none` (a): `none` and `acp` say "takes no images"; the prefix is typed
 * only when it is short and plain (b, `safePrefix`); and a Shell's pane never takes a path, even with an agent running inside it (c).
 * Undefined: the pane is not an agent's, its machine is away, it is a Shell, or the machine's kinds are not read yet; nothing is said.
 */
export function paneImagesFor(agent: AgentTileModel, machines: ReadonlyMap<string, PaneMachine>, send: AttachTarget['send'],
  onGranted: (node: string, listener: () => void) => () => void,
  pasteOf: (node: string, kind: string) => { image: string; prefix: string } | undefined): PaneImages | PaneImagesOff | undefined {
  if (agent.terminal === false || agent.closed) return undefined;
  const own = agent.hostKind || agent.kind || '';
  if (own === 'shell') return undefined;
  const node = machineKey(agent);
  const m = machines.get(node);
  if (!m || !m.online) return undefined;
  if (!m.capabilities?.includes(AGENT_ATTACH_CAPABILITY)) return 'machine';
  const paste = pasteOf(node, own);
  if (!paste) return undefined;
  if (paste.image !== 'path') return 'kind';
  const slash = agent.id.indexOf('/');
  return {
    node,
    agentId: slash >= 0 ? agent.id.slice(slash + 1) : agent.id,
    send,
    machine: m.name || agent.machine,
    windows: /windows/i.test(m.os),
    prefix: safePrefix(paste.prefix),
    onGranted: (listener) => onGranted(node, listener),
  };
}

/** Where a chat composer's images go (ADR-0199 step 2b): the agent's machine, and its name for the words. */
export interface ComposerImages extends AttachTarget {
  machine: string;
  /** ADR-0199 Amendment B: the machine takes images with no words, so Send goes with an image alone. */
  wordless?: true;
}
type ComposerImageStatus = ComposerImages | 'machine' | 'kind' | undefined;
export type ComposerImagesLookup = (agent: AgentTileModel) => ComposerImageStatus;
/** The window's lookup for chat composers; undefined (no window, a demo, a viewer) means no composer offers images. */
export const ComposerImagesContext = createContext<ComposerImagesLookup | undefined>(undefined);

/**
 * Which chat composers take images (docs/ux/image-paste.md section 2): a chat agent's (no terminal) on a machine that is online and offers
 * `agent.attach.v1`, whose own kind says `acp` in the machine's `agent.kinds` answer. Never a Shell or a closed agent; a kind that says
 * `path`, `none`, nothing or is not listed gets no button (a path kind's images go through its terminal pane). The node sends the images
 * to the agent as image blocks, or as paths in the text when the agent did not say it takes images (internal to the node).
 */
export function composerImagesFor(agent: AgentTileModel, machines: ReadonlyMap<string, PaneMachine>, send: AttachTarget['send'],
  pasteOf: (node: string, kind: string) => { image: string; prefix: string } | undefined): ComposerImageStatus {
  if (agent.terminal !== false || agent.closed) return undefined;
  const own = agent.hostKind || agent.kind || '';
  if (!own || own === 'shell') return undefined;
  const node = machineKey(agent);
  const m = machines.get(node);
  if (!m || !m.online || !m.capabilities) return undefined;
  if (!m.capabilities.includes(AGENT_ATTACH_CAPABILITY)) return 'machine';
  const paste = pasteOf(node, own);
  if (!paste) return undefined;
  if (paste.image !== 'acp') return 'kind';
  const slash = agent.id.indexOf('/');
  return { node, agentId: slash >= 0 ? agent.id.slice(slash + 1) : agent.id, send, machine: m.name || agent.machine,
    ...(m.capabilities.includes(CHAT_IMAGES_ONLY_CAPABILITY) ? { wordless: true as const } : {}) };
}

// ADR-0199 step 2 (t-11708): images picked outside the pane (the phone's Send an image) go to the pane that shows that agent's terminal,
// which sends them as a paste does: the same note, the same wait for the typing OK, the same typed path.
const picked = new EventTarget();
/** Hands `files` to the shown terminal pane of agent `agentId` (its hub-wide key); nothing happens when no pane shows it. */
export function giveImages(agentId: string, files: readonly File[]): void {
  picked.dispatchEvent(new CustomEvent<{ agentId: string; files: readonly File[] }>('picked', { detail: { agentId, files } }));
}
/** Calls `take` with the files given to agent `agentId`'s pane; returns the unsubscribe. */
export function onGivenImages(agentId: string, take: (files: readonly File[]) => void): () => void {
  const on = (e: Event) => { const d = (e as CustomEvent<{ agentId: string; files: readonly File[] }>).detail; if (d.agentId === agentId) take(d.files); };
  picked.addEventListener('picked', on);
  return () => picked.removeEventListener('picked', on);
}
