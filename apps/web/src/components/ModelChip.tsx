import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { refusalWords } from '../net/share';
import { visible } from '../net/view';
import { Icon } from './Icon';
import { plain } from './boardColumns';

/** A provider's name in the UI's words (`provider-<id>` in the locale files), else its id as the manifest wrote it. */
export function providerName(id: string): string {
  if (!id) return '';
  const key = `provider-${id}`;
  const name = t(key);
  return name === key ? id : name;
}

/** The short line ("opus · high") and the whole of it in words (provider, model, effort), or `undefined` when nothing is known. */
export function modelWords(agent: Pick<AgentTileModel, 'model' | 'effort' | 'provider'>): { short: string; full: string } | undefined {
  const model = visible(plain(agent.model ?? '', 48));
  const effort = visible(plain(agent.effort ?? '', 24));
  if (!model && !effort) return undefined;
  const provider = providerName(agent.provider ?? '');
  const full = [provider && t('agent-provider-title', { value: provider }), model && t('agent-model-title', { value: model }), effort && t('agent-effort-title', { value: effort })]
    .filter(Boolean).join(' · ');
  const short = model ? `${model}${effort ? ` · ${effort}` : ''}` : t('agent-effort-chip', { value: effort });
  return { short, full };
}

// ADR-0123: the model an agent runs on and its reasoning effort ("opus · high"), beside its other chips. Both are the agent's own words
// (or the launch settings it was started with), so they are shown as one short plain line; the whole of both, with the provider's name,
// is the tooltip. Nothing when neither is known. `nested`: inside a button (a fleet tile), so it takes no focus of its own and its words
// are the browser's tooltip.
export function ModelChip({ agent, nested }: { agent: Pick<AgentTileModel, 'model' | 'effort' | 'provider'>; nested?: boolean }) {
  const words = modelWords(agent);
  if (!words) return null;
  const props = nested ? { title: words.full } : { tabIndex: 0, 'data-tip': words.full };
  return (
    <span role="img" aria-label={words.full} data-model-chip className="tip ide-chip w-fit max-w-[24ch] flex-none self-center justify-self-start" {...props}>
      <span aria-hidden className="truncate">{words.short}</span>
    </span>
  );
}

// ADR-0122 decision 7: what of Settings → Shared with agents this agent was started with ("2 shared"); the names are the tooltip. It is
// what it started with: a server shared or changed later reaches it at its next start. Amendment B decision 7: an item its machine did
// not give it is counted apart ("1 not given") and the tooltip says why, in the words Settings uses for that machine's refusal. Nothing
// when it was started with none and none was held back.
export function SharedChip({ agent, nested }: { agent: Pick<AgentTileModel, 'sharedItems' | 'notGivenItems'>; nested?: boolean }) {
  const names = (agent.sharedItems ?? []).map((n) => visible(plain(n, 48)));
  const held = agent.notGivenItems ?? [];
  if (names.length === 0 && held.length === 0) return null;
  const full = [
    ...(names.length ? [t('agent-shared-title', { count: names.length, names: names.join(', ') })] : []),
    ...held.map((i) => {
      const words = refusalWords({ node: '', code: 'share.refused', reason: i.code });
      return t('agent-not-given-line', { name: visible(plain(i.name, 48)), reason: t(words.key, words.args) });
    }),
  ].join(' ');
  const short = [
    ...(names.length ? [t('agent-shared-chip', { count: names.length })] : []),
    ...(held.length ? [t('agent-not-given-chip', { count: held.length })] : []),
  ].join(' · ');
  const props = nested ? { title: full } : { tabIndex: 0, 'data-tip': full };
  return (
    <span role="img" aria-label={full} data-shared-chip className="tip ide-chip w-fit flex-none items-center gap-1 self-center" {...props}>
      <Icon name="puzzle" className="size-3.5" /><span aria-hidden>{short}</span>
    </span>
  );
}
