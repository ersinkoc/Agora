import { FluentResource, type Message } from '@fluent/bundle';
import { expect, it } from 'vitest';

const sources = import.meta.glob('../../../locales/en/*.ftl', { eager: true, import: 'default', query: '?raw' });
const internalWords = /\b(?:hubs?|nodes?|work[- ]?trees?|leas(?:e|es|ed|ing)|meshes?|approvals?|blocked)\b/i;

function visibleText(pattern: Message['value']): string[] {
  if (typeof pattern === 'string') return [pattern];
  return (pattern ?? []).flatMap((element) => {
    if (typeof element === 'string') return [element];
    if (element.type === 'str') return [element.value];
    if (element.type === 'select') return element.variants.flatMap(({ value }) => visibleText(value));
    return [];
  });
}

function withoutCommandLiterals(text: string): string {
  return text
    // These are commands and paths that readers type or copy as written.
    .replace(/\bagora (?:hub|node|mesh|manual mesh)\b/g, '')
    .replace(/(?:~\/\.agora\/hub\/ca\.pem|--(?:hub(?:-dir)?|old-hub|from-hub)\b|\bagora-mesh\b)/g, '')
    // Literal file names, configuration keys, and the sample host in join help.
    // The unreadable connection record is named so the person can find that exact file.
    .replace(/"hub-record"/g, '')
    // ADR-0019 Amendment D (t-6297): the machine's policy key for a restart from the window, as the person edits it.
    .replace(/\b(?:agora-(?:hub|node)|hub\.(?:db|example)|node\.toml|mesh\.tell_idle|approvals\.signed_detail|node\.policy_not_understood|node\.restart)\b/g, '')
    // ADR-0019 Amendment C (t-5509): the hub's policy file and its key, as the person edits them.
    .replace(/\b(?:hub-policy\.toml|hub\.releases\.(?:check|fetch))\b/g, '');
}

it('uses UI vocabulary in the English locale', () => {
  const violations: string[] = [];
  for (const [file, source] of Object.entries(sources)) {
    for (const message of new FluentResource(String(source)).body) {
      for (const text of [message.value, ...Object.values(message.attributes)].flatMap(visibleText)) {
        // Help shows the command grammar, including the machine-readable state literals.
        if (message.id === 'cli-usage' || message.id === 'cli-agent-wait-bad-state') continue;
        // ADR-0024 Amendment A gives the machine running the service this role label.
        if (message.id === 'shell-machine-hub' && text === 'Hub') continue;
        // ADR-0163 (accepted by the maintainer, who asked for this column by name) names the Board's column of waiting tasks Blocked. An
        // agent's own state is still never called blocked: that is Needs you (docs/ux/visual-language.md).
        if (message.id === 'board-col-blocked' && text === 'Blocked') continue;
        // The Settings role description quotes the canonical instruction sent to the agent.
        const prose = message.id === 'team-role-leader-about'
          ? text.replace('Ask the owner for decisions that require their approval.', '')
          : text;
        if (internalWords.test(withoutCommandLiterals(prose))) {
          violations.push(`${file.split('/').pop()} ${message.id} = ${text.trim()}`);
        }
      }
    }
  }
  expect(violations).toEqual([]);
});
