// Types for writing an Agora plugin: the `agora` object the window's loader gives a plugin's frame, what each capability answers, and
// the messages the loader exchanges with the window (protocol version 1, rung 1 of ADR-0114; docs/ux/plugins.md).
//
// In your entry script (plain JavaScript is fine), put these two lines at the top and your editor checks your calls:
//
//   // @ts-check
//   /// <reference path="agora-plugin.d.ts" />
//
// This file is never packed into the package (as README.md is not), so it needs no hash in the manifest. `agora plugin new` puts it in
// every new plugin folder. It is checked against the window's own types (apps/web/plugins/tsconfig.json, `npm run typecheck`), so it
// says exactly what the window does.

declare namespace AgoraPlugin {
  /** What a plugin may ask to see. Each is read-only, scoped to what the person can already see, and granted by the person one by one. */
  type ReadCapability = 'agents.read' | 'usage.read' | 'tasks.read' | 'changes.read' | 'chat.read' | 'theme.read' | 'pane.context';
  /** What a plugin may ask to do, granted the same way, and taken only during the person's turn with its frame (they just clicked or
   *  typed in it): `pane.open` opens one of its own panels beside its pane; `agent.focus` brings an agent it knows to the front;
   *  `prompt.prepare` writes a message into a chat agent's box for the person to read and send (it never sends one); `commands.add`
   *  lists the manifest's `commands` in the palette, where the person can give them keys (see `onCommand`). */
  type ActionCapability = 'pane.open' | 'agent.focus' | 'prompt.prepare' | 'commands.add';
  type PresentationCapability = 'status.show' | 'notice.show';
  type PresentationIcon = 'check' | 'clock' | 'gauge' | 'branch' | 'terminal' | 'code' | 'upload' | 'download' | 'puzzle';
  type StatusTone = 'neutral' | 'working' | 'done';
  type PresentationError = 'not-granted' | 'busy' | 'unavailable' | 'too-fast' | 'bad-text' | 'bad-icon';
  type Capability = ReadCapability | ActionCapability | PresentationCapability;

  /** Why a read or a watch was refused: the `message` of the Error `agora.read` rejects with and `agora.watch` hands to `onError`.
   *  - `not-granted`: the person did not allow this capability (or has not looked at a new version's request yet);
   *  - `unknown-capability`: no such capability;
   *  - `unavailable`: nothing to answer (`changes.read` and `chat.read` in a pane bound to no agent, or a read that failed);
   *  - `too-many`: more than 16 watches at once, or a watch id used twice. */
  type ReadError = 'not-granted' | 'unknown-capability' | 'unavailable' | 'too-many';

  /** Why an action was not taken: the `message` of the Error `agora.open` and `agora.focus` reject with.
   *  - `not-granted`: the person did not allow this capability;
   *  - `no-gesture`: not during the person's turn with this frame (call it from their click or key in your panel, once per gesture);
   *  - `busy`: a dialog or a request has the window, or (`prepare`) the agent's message box already holds text;
   *  - `unavailable`: no such panel of yours, or an agent your view does not hold (from `agents.read` or `pane.context`), or a tool
   *    panel without an agent, or a global panel with one;
   *  - `no-room`: the layout is full, or the window is too narrow to show another pane;
   *  - `too-fast`: more than one action a second (a burst of two);
   *  - `bad-text`: (`prepare`) empty text, a control character other than a new line or a tab, an invisible or direction-changing
   *    character, or a leading `/`;
   *  - `too-long`: a panel id over 40 characters, an agent id over 128 or a text over 4,096, refused before it is sent. */
  type ActionError = 'not-granted' | 'no-gesture' | 'busy' | 'unavailable' | 'no-room' | 'too-fast' | 'bad-text';

  type AgentState = 'working' | 'needs-you' | 'finished' | 'idle' | 'unknown';

  /** An agent (`agents.read`): who it is, what it is doing, where. Never its terminal, its requests or whether it asks. */
  interface Agent {
    id: string;
    name: string;
    kind: string;
    state: AgentState;
    machine: string;
    project: string;
    closed: boolean;
  }

  /** An agent's usage (`usage.read`). Never money. */
  interface AgentUsage {
    id: string;
    name: string;
    tokens: number;
    contextPercent?: number;
    activeMs?: number;
  }

  /** A shared task (`tasks.read`). Never held files or leases. */
  interface Task {
    id: string;
    title: string;
    status: 'open' | 'claimed' | 'done';
    owner: string;
  }

  /** A project's shared tasks (`tasks.read`). */
  interface Board {
    project: string;
    tasks: Task[];
  }

  /** The pane the plugin is drawn in (`pane.context`): its kind, what it follows, and the agent it is bound to. */
  interface Pane {
    id: string;
    kind: 'global' | 'tool';
    follows?: 'attention' | 'selection';
    agent?: { id: string; name: string };
  }

  /** The window's colours as it draws them now (`theme.read`): `tokens` maps a design token (`surface-0`, `text`, `accent`, …) to a CSS
   *  colour. */
  interface Theme {
    scheme: 'dark' | 'light';
    tokens: { [token: string]: string };
  }

  /** One line of a changed file's diff (`changes.read`). */
  interface DiffLine {
    kind: 'add' | 'del' | 'ctx' | 'hunk';
    text: string;
    /** Its number in the old file. */
    old?: number;
    /** Its number in the new file. */
    new?: number;
  }

  /** A changed file of the bound agent (`changes.read`). A file the machine keeps secret has its counts only (`secret`, no lines). */
  interface ChangedFile {
    path: string;
    oldPath?: string;
    status: 'added' | 'deleted' | 'modified' | 'renamed';
    binary: boolean;
    added: number;
    removed: number;
    secret?: boolean;
    /** Some of its lines were left out (the diff was cut, or the 5,000-line limit was reached). */
    partial?: boolean;
    lines: DiffLine[];
  }

  /** An entry of the bound agent's conversation as the window shows it, already redacted (`chat.read`). Never a request for approval. */
  interface ChatEntry {
    id: number;
    atMs: number;
    role: 'agent' | 'user';
    kind: 'text' | 'tool' | 'plan' | 'diff' | 'notice' | 'thought';
    text: string;
    path?: string;
    /** A notice says what happened as a code and its parameters, not as text. */
    code?: string;
    params?: { [name: string]: string };
    callKind?: 'read' | 'edit' | 'delete' | 'move' | 'search' | 'run' | 'think' | 'fetch' | 'other';
    status?: 'pending' | 'in_progress' | 'completed' | 'failed';
    output?: string;
    steps?: { text: string; status?: 'pending' | 'in_progress' | 'completed' }[];
  }

  /** What each capability answers. Lists and texts are bounded: 500 agents, 500 tasks, 200 entries, 5,000 diff lines, 8,192
   *  characters a text. */
  interface Answers {
    'agents.read': { agents: Agent[] };
    'usage.read': { agents: AgentUsage[]; totalTokens: number };
    'tasks.read': { boards: Board[] };
    'changes.read': { agent: string; files: ChangedFile[] };
    'chat.read': { agent: string; entries: ChatEntry[] };
    'theme.read': Theme;
    'pane.context': { pane: Pane };
  }

  /** The global `agora`, ready before the entry script runs. */
  interface Api {
    /** The message set's version. */
    readonly version: 1;
    /** This plugin, as its manifest names it. */
    readonly plugin: { readonly id: string; readonly name: string; readonly version: string };
    /** The id of the panel this frame draws (one of the manifest's `panels`). */
    readonly panel: string;
    /** The window's colour scheme when the frame started (watch `theme.read` to follow changes). */
    readonly scheme: 'dark' | 'light';
    /** The capabilities the person allowed this plugin. */
    readonly granted: readonly Capability[];
    /** One answer. Rejects with an Error whose message is a `ReadError`. */
    read<C extends ReadCapability>(cap: C): Promise<Answers[C]>;
    /** An answer now and one on each change, until the returned function is called. `onError` gets an Error whose message is a
     *  `ReadError`; after it, the watch has ended. At most 16 at once. */
    watch<C extends ReadCapability>(cap: C, onData: (data: Answers[C]) => void, onError?: (error: Error) => void): () => void;
    /** `pane.open`: opens one of this plugin's panels (its id in the manifest) beside this pane, or brings a pane that shows it to the
     *  front. A `tool` panel needs the id of an agent your view holds; a `global` one takes none. Resolves once the window did it (the
     *  keyboard is then on that pane, and this frame needs a new click before it acts again); rejects with an Error whose message is an
     *  `ActionError` or `too-long`. */
    open(panel: string, agentId?: string | null): Promise<null>;
    /** `agent.focus`: brings an agent your view holds to the front (the pane that follows the selection, the pane that shows it, or a
     *  new pane beside this one). Resolves and rejects as `open` does. */
    focus(agentId: string): Promise<null>;
    /** `prompt.prepare`: writes `text` into the message box of a chat agent your view holds, after bringing it forward as `focus` does,
     *  for the person to read and send; the window marks it as yours and never sends it. A terminal agent, an ended one or a window that
     *  cannot type is `unavailable`; a box that holds text is `busy`. Resolves and rejects as `open` does. */
    prepare(agentId: string, text: string): Promise<null>;
    /** `status.show`: set one plain-text segment (up to 32 characters) or clear it with null. */
    status(text: string | null, options?: { icon?: PresentationIcon; tone?: StatusTone }): Promise<null>;
    /** `notice.show`: ask the window to show one plain-text notice of up to 120 characters. */
    notice(text: string, options?: { icon?: PresentationIcon }): Promise<null>;
    /** `commands.add`: the one handler for this plugin's own commands (its manifest's `commands`), called with the command's id when the
     *  person runs one from the palette or a key they gave it, and only while this panel is drawn. For 2 seconds after, the frame may take
     *  one action (`open`, `focus`, `prepare`) without a click in it. Setting another replaces it. */
    onCommand(handler: (commandId: string) => void): void;
    /** A `blob:` address of one of the plugin's own images or fonts (by its file name), or undefined. */
    file(name: string): string | undefined;
  }

  // The messages under `agora` (a plugin does not send these itself; the loader does). Every one is `{ agora: 1, type, … }`. The window
  // takes at most 20 a second (a burst of 40) and stops the frame at a message of any other shape.

  /** From the frame to the window. */
  type FrameMessage =
    | { agora: 1; type: 'boot' }
    /** The person pressed the safe-mode key while this frame had the keyboard; the window acts only on their own key press. */
    | { agora: 1; type: 'safe-key' }
    | { agora: 1; type: 'read'; id: number; cap: string }
    | { agora: 1; type: 'watch'; id: number; cap: string }
    | { agora: 1; type: 'unwatch'; id: number }
    | { agora: 1; type: 'open'; id: number; panel: string; agent: string | null }
    | { agora: 1; type: 'focus'; id: number; agent: string }
    | { agora: 1; type: 'prepare'; id: number; agent: string; text: string }
    | { agora: 1; type: 'status'; id: number; text: string | null; icon?: string; tone?: string }
    | { agora: 1; type: 'notice'; id: number; text: string; icon?: string };

  /** From the window to the frame. */
  type HostMessage =
    | {
        agora: 1;
        type: 'load';
        plugin: { id: string; name: string; version: string };
        panel: string;
        granted: Capability[];
        entry: string;
        scheme: 'dark' | 'light';
        lang: string;
        dir: 'ltr' | 'rtl';
        files: { name: string; type: string; bytes: Uint8Array }[];
      }
    | { agora: 1; type: 'result'; id: number; ok: true; data: unknown }
    | { agora: 1; type: 'result'; id: number; ok: false; error: ReadError | ActionError | PresentationError }
    | { agora: 1; type: 'update'; id: number; data: unknown }
    | { agora: 1; type: 'command'; command: string };
}

declare const agora: AgoraPlugin.Api;
