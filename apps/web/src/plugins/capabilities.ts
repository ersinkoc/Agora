// What a plugin may ask for (ADR-0114 decision 3 and Amendment B). The read capabilities are rung 1: each is read-only and scoped to what
// the person can already see in this window. The action capabilities (Amendment B, P1) let it act on the window's layout, and only
// during the person's turn with its frame: open one of its own panels beside its pane, or bring an agent the person can see to the
// front, or write a message into a chat agent's box for the person to read and send. The person grants each one by one (docs/ux/plugins.md). A name not in these lists is refused when a package names it, and
// answered "unknown capability" when a frame asks for it.
export const READ_CAPABILITIES = ['agents.read', 'usage.read', 'tasks.read', 'changes.read', 'chat.read', 'theme.read', 'pane.context'] as const;
export const ACTION_CAPABILITIES = ['pane.open', 'agent.focus', 'prompt.prepare', 'commands.add'] as const;
export const PRESENTATION_CAPABILITIES = ['status.show', 'notice.show'] as const;
export const CAPABILITIES = [...READ_CAPABILITIES, ...ACTION_CAPABILITIES, ...PRESENTATION_CAPABILITIES] as const;
export type ReadCapability = (typeof READ_CAPABILITIES)[number];
export type ActionCapability = (typeof ACTION_CAPABILITIES)[number];
export type PresentationCapability = (typeof PRESENTATION_CAPABILITIES)[number];
export type Capability = (typeof CAPABILITIES)[number];
export const isCapability = (v: unknown): v is Capability => typeof v === 'string' && (CAPABILITIES as readonly string[]).includes(v);
export const isReadCapability = (v: unknown): v is ReadCapability => typeof v === 'string' && (READ_CAPABILITIES as readonly string[]).includes(v);
export const isActionCapability = (v: unknown): v is ActionCapability => typeof v === 'string' && (ACTION_CAPABILITIES as readonly string[]).includes(v);
export const isPresentationCapability = (v: unknown): v is PresentationCapability => typeof v === 'string' && (PRESENTATION_CAPABILITIES as readonly string[]).includes(v);

/** The Fluent key of a capability's plain words on the install screen (`plugin-cap-agents-read`, …). */
export const capabilityKey = (c: Capability) => `plugin-cap-${c.replace(/\./g, '-')}`;
