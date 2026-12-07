// t-3728 (ADR-0041 Amendment B, C): what the typing bar's Allow signs. The owner chooses how long (15 min, 1 h, 4 h or 8 h, the node's
// longest), how far (this agent, every agent in its project, every agent on its machine) and whether sending it messages comes with
// typing. The ask built here is the one signed and the one the bar's sentence states, so the words never say more or less than the
// grant. The last choice is kept on this device as the next default; nothing of it leaves the browser.
import type { GrantAsk } from '../net/grant';
import { visible } from '../net/hidden';

export const TYPING_MINUTES = [15, 60, 240, 480] as const;
export type TypingMinutes = (typeof TYPING_MINUTES)[number];
export type TypingScope = 'agent' | 'project' | 'machine';

export interface TypingChoice {
  minutes: TypingMinutes;
  scope: TypingScope;
  /** A wider grant also covers sending messages (`agent.prompt`) to the agents in its reach that have no terminal. */
  messages: boolean;
}

export const DEFAULT_TYPING_CHOICE: TypingChoice = { minutes: 60, scope: 'agent', messages: false };

/** What the pane knows of where its agent runs: the project's id and name, and the machine's name. */
export interface TypingPlaces {
  projectId?: string;
  project?: string;
  machine?: string;
}

/** The places of an agent as its pane shows them (names made visible, the project's id when its name is not known). */
export function typingPlaces(a: { projectId?: string; project?: string; machine?: string }): TypingPlaces {
  const project = a.project || a.projectId;
  return { projectId: a.projectId, project: project ? visible(project) : undefined, machine: a.machine ? visible(a.machine) : undefined };
}

const KEY = 'agora.typingOk.v1';
const SCOPES: readonly TypingScope[] = ['agent', 'project', 'machine'];

export function parseTypingChoice(raw: string | null | undefined): TypingChoice {
  if (!raw) return DEFAULT_TYPING_CHOICE;
  try {
    const v = JSON.parse(raw) as Partial<Record<keyof TypingChoice, unknown>>;
    const minutes = TYPING_MINUTES.find((m) => m === v.minutes) ?? DEFAULT_TYPING_CHOICE.minutes;
    const scope = SCOPES.find((s) => s === v.scope) ?? DEFAULT_TYPING_CHOICE.scope;
    return { minutes, scope, messages: v.messages === true };
  } catch {
    return DEFAULT_TYPING_CHOICE;
  }
}

export function readTypingChoice(store: Pick<Storage, 'getItem'> | undefined = defaultStore()): TypingChoice {
  try { return parseTypingChoice(store?.getItem(KEY)); } catch { return DEFAULT_TYPING_CHOICE; }
}

export function saveTypingChoice(choice: TypingChoice, store: Pick<Storage, 'setItem'> | undefined = defaultStore()): void {
  try { store?.setItem(KEY, JSON.stringify(choice)); } catch { /* not kept: the default holds next time */ }
}

function defaultStore(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}

/** The scope this pane can offer: a project only when its id is known and the machine only when its name is (the sentence names
 *  what it covers), so a remembered wider scope falls back to this agent. */
export function offeredScope(scope: TypingScope, places: TypingPlaces): TypingScope {
  if (scope === 'project' && !places.projectId) return 'agent';
  if (scope === 'machine' && !places.machine) return 'agent';
  return scope;
}

/**
 * The grant the choice asks for, from the ask the machine's refusal gave (`agent:<id>` scope, `terminal.input`). A wider scope replaces
 * the agent with its project or the machine; messages adds `agent.prompt`; the length is the chosen minutes.
 */
export function typingAsk(base: GrantAsk, choice: TypingChoice, places: TypingPlaces): GrantAsk {
  const scope = offeredScope(choice.scope, places);
  // ADR-0041 Amendment A: a message to a terminal agent types into its terminal, so typing into this agent already covers sending it
  // messages. Only a wider grant needs `agent.prompt`, for the agents in its reach that have no terminal.
  const messages = choice.messages && scope !== 'agent';
  const commands = messages && !base.commands.includes('agent.prompt') ? [...base.commands, 'agent.prompt'] : base.commands;
  return {
    scope: scope === 'machine' ? 'node' : scope === 'project' ? `project:${places.projectId ?? ''}` : base.scope,
    commands,
    kind: base.kind,
    ttlMs: choice.minutes * 60 * 1000,
  };
}
