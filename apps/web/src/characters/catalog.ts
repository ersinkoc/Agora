/** Original identity artwork only. Import through load.ts; never from the sign-in entry. */
export const CHARACTER_IDS = Object.freeze(['visor', 'pilot', 'scout', 'orb', 'console', 'spark', 'goggles', 'compass', 'parachute', 'toolbox', 'planter', 'crescent', 'spool', 'skater', 'sunflower', 'factory'] as const);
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

function character(id: CharacterId, emoji: string, head: string, face: string, trim = '', gaze = eyes, smile = mouth): AgentCharacter {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="currentColor"><path fill-rule="evenodd" d="${head}${face}"/>${trim}<g fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round">${gaze}${smile}</g></svg>`;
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
  'goggles': character('goggles', '🥽',
    'M15 17h8l6 5h6l6-5h8a12 12 0 0 1 12 12v12a12 12 0 0 1-12 12H15A12 12 0 0 1 3 41V29a12 12 0 0 1 12-12Z',
    'M14 25h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5h-8a5 5 0 0 1-5-5v-8a5 5 0 0 1 5-5ZM42 25h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5h-8a5 5 0 0 1-5-5v-8a5 5 0 0 1 5-5Z',
    '',
    '<path d="M18 30v7m28-7v7" stroke-width="4.5"/>',
    '<path d="M28 47q4 4 8 0" stroke-width="2.5"/>'),
  'compass': character('compass', '🧭',
    'M56 34a24 24 0 1 1-48 0a24 24 0 1 1 48 0Z',
    'M49 34a17 17 0 1 1-34 0a17 17 0 1 1 34 0Z',
    '<path d="M28 4h8v8h-8ZM32 17l5 13-5-3-5 3Z"/>',
    '<path d="M25 35v4m14-4v4"/>',
    '<path d="M28 45q4 4 8 0" stroke-width="2.5"/>'),
  'parachute': character('parachute', '🪂',
    'M5 25C8 12 19 5 32 5s24 7 27 20q-7-5-14 0-7-5-13 0-7-5-13 0-7-5-14 0ZM24 33h16a9 9 0 0 1 9 9v9a9 9 0 0 1-9 9H24a9 9 0 0 1-9-9v-9a9 9 0 0 1 9-9Z',
    'M25 39h14a4 4 0 0 1 4 4v7a4 4 0 0 1-4 4H25a4 4 0 0 1-4-4v-7a4 4 0 0 1 4-4Z',
    '<path d="m14 24 9 12m27-12-9 12" fill="none" stroke="currentColor" stroke-width="3"/>',
    '<path d="M26 43v3m12-3v3"/>',
    '<path d="M29 50q3 3 6 0" stroke-width="2.5"/>'),
  'toolbox': character('toolbox', '🧰',
    'M24 5h16a5 5 0 0 1 5 5v11h-7V12H26v9h-7V10a5 5 0 0 1 5-5ZM14 19h36a7 7 0 0 1 7 7v25a7 7 0 0 1-7 7H14a7 7 0 0 1-7-7V26a7 7 0 0 1 7-7Z',
    'M21 29h22a7 7 0 0 1 7 7v7a7 7 0 0 1-7 7H21a7 7 0 0 1-7-7v-7a7 7 0 0 1 7-7Z',
    '',
    '<path d="M25 34v4m14-4v4"/>',
    '<path d="M28 44q4 4 8 0" stroke-width="2.5"/>'),
  'planter': character('planter', '🪴',
    'M10 26h44l-5 27q-1 6-7 6H22q-6 0-7-6Z',
    'M24 34h16a6 6 0 0 1 6 6v6a6 6 0 0 1-6 6H24a6 6 0 0 1-6-6v-6a6 6 0 0 1 6-6Z',
    '<path d="M30 28V12h4v16ZM32 16C17 17 12 11 13 5c12-1 19 3 19 11ZM33 22C34 9 44 5 52 7c1 9-7 15-19 15Z"/>',
    '<path d="M25 39v4m14-4v4"/>',
    '<path d="M28 48q4 4 8 0" stroke-width="2.5"/>'),
  'crescent': character('crescent', '🌙',
    'M48 4C22-3 2 17 4 37C6 59 32 69 52 53C37 57 28 45 31 27C34 15 40 8 48 4Z',
    'M25 33a8 11 0 1 1-16 0a8 11 0 1 1 16 0Z',
    '',
    '<path d="M13 28v5m8-5v5"/>',
    '<path d="M13 39q4 4 8 0" stroke-width="2.5"/>'),
  'spool': character('spool', '🧵',
    'M13 7h38v11h-6v28h6v11H13V46h6V18h-6Z',
    'M27 23h10a5 5 0 0 1 5 5v10a5 5 0 0 1-5 5H27a5 5 0 0 1-5-5V28a5 5 0 0 1 5-5Z',
    '',
    '<path d="M27 29v4m10-4v4"/>',
    '<path d="M29 38q3 3 6 0" stroke-width="2.5"/>'),
  'skater': character('skater', '🛹',
    'M3 21q3 6 10 6h38q7 0 10-6l2 2q0 25-13 25H14Q1 48 1 23Z',
    'M25 31h14a4 4 0 0 1 4 4v3a4 4 0 0 1-4 4H25a4 4 0 0 1-4-4v-3a4 4 0 0 1 4-4Z',
    '<path d="M15 46h4v8h-4ZM45 46h4v8h-4ZM22 54a5 5 0 1 1-10 0a5 5 0 1 1 10 0ZM52 54a5 5 0 1 1-10 0a5 5 0 1 1 10 0Z"/>',
    '<path d="M27 33v3m10-3v3"/>',
    '<path d="M29 39q3 2 6 0" stroke-width="2.5"/>'),
  'sunflower': character('sunflower', '🌻',
    'M32 7C38 0 46 5 43 12C53 10 57 19 49 24C58 29 53 38 44 36C47 46 37 49 32 41C26 49 17 45 20 37C10 40 6 31 14 26C5 20 10 11 20 13C16 3 26 0 32 7Z',
    'M43 25a11 11 0 1 1-22 0a11 11 0 1 1 22 0Z',
    '<path d="M30 43h4v18h-4ZM30 54C23 44 16 45 15 48c2 7 8 10 15 10Z"/>',
    '<path d="M27 23v4m10-4v4"/>',
    '<path d="M28 32q4 3 8 0" stroke-width="2.5"/>'),
  'factory': character('factory', '🏭',
    'M5 29l14-9v9l14-9v9l20-9v38H5Z',
    'M18 36h22a5 5 0 0 1 5 5v6a5 5 0 0 1-5 5H18a5 5 0 0 1-5-5v-6a5 5 0 0 1 5-5Z',
    '<path d="M45 6h8v23h-8Z"/>',
    '<path d="M23 41v3m12-3v3"/>',
    '<path d="M25 48q4 3 8 0" stroke-width="2.5"/>'),
});

const kinds: Readonly<Record<string, CharacterId>> = Object.freeze({
  codex: 'visor', 'codex-acp': 'visor', 'registry-codex-acp': 'visor',
  claude: 'pilot', 'claude-code': 'pilot', 'claude-acp': 'pilot', 'registry-claude-acp': 'pilot',
  wrongstack: 'scout', 'wrongstack-acp': 'scout',
  antigravity: 'orb', 'antigravity-acp': 'orb',
  opencode: 'console', 'opencode-acp': 'console', 'registry-opencode': 'console',
  'registry-gemini': 'goggles', 'gemini': 'goggles', 'gemini-cli': 'goggles',
  'registry-cursor': 'compass',
  'registry-github-copilot': 'parachute', 'registry-github-copilot-cli': 'parachute',
  'registry-goose': 'toolbox', 'goose': 'toolbox',
  'registry-qwen-code': 'planter',
  'registry-kimi': 'crescent', 'registry-kimi-code': 'crescent',
  'registry-cline': 'spool',
  'registry-devin': 'skater',
  'registry-junie': 'sunflower',
  'registry-factory-droid': 'factory',
});


// Other reviewed registry families have distinct emoji on the neutral Spark mask.
// Unicode age verified against Unicode 13 DerivedAge.txt; all entries are <= 13.
const sparkEmoji = (emoji: string): AgentCharacter => Object.freeze({ ...CHARACTERS.spark, emoji });
const emojiKinds: Readonly<Record<string, AgentCharacter>> = Object.freeze({
  'registry-amp-acp': sparkEmoji('📣'), // Unicode 6.0
  'registry-auggie': sparkEmoji('🦾'), // Unicode 12.0
  'registry-autohand': sparkEmoji('🧤'), // Unicode 10.0
  'registry-bob': sparkEmoji('🧢'), // Unicode 10.0
  'registry-codebuddy-code': sparkEmoji('🤝'), // Unicode 9.0
  'registry-cortex-code': sparkEmoji('🧠'), // Unicode 10.0
  'registry-corust-agent': sparkEmoji('🔩'), // Unicode 6.0
  'registry-crow-cli': sparkEmoji('🪁'), // Unicode 12.0
  'registry-dimcode': sparkEmoji('💡'), // Unicode 6.0
  'registry-dirac': sparkEmoji('🎹'), // Unicode 6.0
  'registry-glm-acp-agent': sparkEmoji('📐'), // Unicode 6.0
  'registry-grok-build': sparkEmoji('🪀'), // Unicode 12.0
  'registry-harn': sparkEmoji('🪢'), // Unicode 13.0
  'registry-kilo': sparkEmoji('🏺'), // Unicode 8.0
  'registry-kimchi': sparkEmoji('🥬'), // Unicode 11.0
  'registry-kiro': sparkEmoji('🔔'), // Unicode 6.0
  'registry-minimax-code': sparkEmoji('🪆'), // Unicode 13.0
  'registry-mistral-vibe': sparkEmoji('🎷'), // Unicode 6.0
  'registry-muse-code': sparkEmoji('🎨'), // Unicode 6.0
  'registry-nova': sparkEmoji('🔭'), // Unicode 6.0
  'registry-pi-acp': sparkEmoji('🥧'), // Unicode 10.0
  'registry-poolside': sparkEmoji('🏊'), // Unicode 6.0
  'registry-qoder': sparkEmoji('🔑'), // Unicode 6.0
  'registry-sigit': sparkEmoji('📎'), // Unicode 6.0
  'registry-stakpak': sparkEmoji('🎒'), // Unicode 6.0
});

/** Exact known aliases only. Unknown/custom kinds get the same harmless fallback. */
export function characterForKind(kind?: string | null): AgentCharacter {
  const id = kind != null && Object.hasOwn(kinds, kind) ? kinds[kind] : undefined;
  if (id !== undefined) return CHARACTERS[id];
  return (kind != null && Object.hasOwn(emojiKinds, kind) ? emojiKinds[kind] : undefined) ?? CHARACTERS.spark;
}
