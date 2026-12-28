/** Original identity artwork only. Import through load.ts; never from the sign-in entry. */
export const CHARACTER_IDS = Object.freeze(['visor', 'pilot', 'scout', 'orb', 'console', 'spark'] as const);
export type CharacterId = typeof CHARACTER_IDS[number];

export interface AgentCharacter {
  readonly id: CharacterId;
  readonly emoji: string;
  /** Trusted bundled alpha-mask URL. The consumer supplies colour; no inline markup is needed. */
  readonly svg: string;
}

// The face is a transparent cutout, so mask-image preserves the eyes and takes the agent's assigned colour.
// No paint-server IDs, fixed colours, state marks, animation, external resources or executable SVG content.
const eyes = '<path d="M25 33v4m14-4v4"/>';
const mouth = '<path d="M28 42q4 4 8 0" stroke-width="2.5"/>';

function character(id: CharacterId, emoji: string, head: string, face: string, trim = '', gaze = eyes): AgentCharacter {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="currentColor"><path fill-rule="evenodd" d="${head}${face}"/>${trim}<g fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round">${gaze}${mouth}</g></svg>`;
  return Object.freeze({ id, emoji, svg: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}` });
}

export const CHARACTERS: Readonly<Record<CharacterId, AgentCharacter>> = Object.freeze({
  visor: character('visor', '🤖',
    'M22 13h20a10 10 0 0 1 10 10v20a10 10 0 0 1-10 10H22a10 10 0 0 1-10-10V23a10 10 0 0 1 10-10Z',
    'M24 26h16a8 8 0 0 1 8 8v6a8 8 0 0 1-8 8H24a8 8 0 0 1-8-8v-6a8 8 0 0 1 8-8Z',
    '<path d="M12 25H8v15h4Zm40 0h4v15h-4Z"/>'),
  pilot: character('pilot', '🦊',
    'M32 4C18 4 8 15 8 30v14c0 10 8 16 18 16h12c10 0 18-6 18-16V30C56 15 46 4 32 4Z',
    'M24 20h16a9 9 0 0 1 9 9v12a9 9 0 0 1-9 9H24a9 9 0 0 1-9-9V29a9 9 0 0 1 9-9Z',
    '<rect x="2" y="24" width="8" height="20" rx="2"/><rect x="54" y="24" width="8" height="20" rx="2"/>'),
  scout: character('scout', '👾',
    'M15 34a17 17 0 0 1 34 0v15a5 5 0 0 1-5 5H20a5 5 0 0 1-5-5Z',
    'M30 28h4a11 11 0 0 1 11 11a11 11 0 0 1-11 11h-4a11 11 0 0 1-11-11a11 11 0 0 1 11-11Z',
    '<path d="M30 7h4v12h-4Z"/><circle cx="32" cy="7" r="4"/>',
    '<circle cx="32" cy="35" r="4" fill="currentColor" stroke="none"/>'),
  orb: character('orb', '🛸',
    'M14 30C15 18 22 10 32 10s17 8 18 20l12 5c0 8-16 19-30 19S2 43 2 35Z',
    'M46 34a14 12 0 1 1-28 0a14 12 0 1 1 28 0Z'),
  console: character('console', '🧩',
    'M11 12h42a5 5 0 0 1 5 5v26a5 5 0 0 1-5 5H11a5 5 0 0 1-5-5V17a5 5 0 0 1 5-5Z',
    'M17 20h30a3 3 0 0 1 3 3v20a3 3 0 0 1-3 3H17a3 3 0 0 1-3-3V23a3 3 0 0 1 3-3Z',
    '<path d="M27 48h10v5H27Z"/><rect x="16" y="53" width="32" height="6" rx="2"/>'),
  spark: character('spark', '🔷',
    'M32 5c7 0 8 13 13 17s14 4 14 11-10 9-14 13-6 13-13 13-9-10-13-14S5 40 5 33s10-9 14-13S25 5 32 5Z',
    'M49 35a17 12 0 1 1-34 0a17 12 0 1 1 34 0Z'),
});

const kinds: Readonly<Record<string, CharacterId>> = Object.freeze({
  codex: 'visor', 'codex-acp': 'visor',
  claude: 'pilot', 'claude-code': 'pilot', 'claude-acp': 'pilot',
  wrongstack: 'scout', 'wrongstack-acp': 'scout',
  antigravity: 'orb', 'antigravity-acp': 'orb',
  opencode: 'console', 'opencode-acp': 'console',
});

/** Exact known aliases only. Unknown/custom kinds get the same harmless fallback. */
export function characterForKind(kind?: string | null): AgentCharacter {
  const id = kind != null && Object.hasOwn(kinds, kind) ? kinds[kind] : undefined;
  return CHARACTERS[id ?? 'spark'];
}
