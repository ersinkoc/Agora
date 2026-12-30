import './agentChoiceWords';
import './agentChoice.css';
import { useEffect, useId, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { agentChoiceOf, agentLooksWriteIssue, useAgentLooksIssue, setAgentChoice, type LookIssue } from '../net/agentLooks';
import { CHARACTER_IDS, characterForId, characterForKind } from '../characters/catalog';
import { PICKER_CHARACTERS, type AgentChoice } from '../characters/choiceIds';
import type { AgentLookTarget } from './AgentLookChoice';
import { AgentAvatar } from './kit/AgentAvatar';
import { Button } from './kit/Button';
import { SegmentedControl } from './kit/SegmentedControl';
import * as Dialog from './kit/Dialog';
import { restoreDialogFocus } from './kit/dialogFocus';

const art = (svg: string): CSSProperties => ({ '--icon': `url(${JSON.stringify(svg)})` } as CSSProperties);
function showChosen(palette: HTMLDivElement | null): void {
  palette?.querySelector<HTMLElement>('[aria-checked=true]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
}
/** Radio-group arrow keys are local to the draft; the actual agent changes only on Save. */
function move(event: KeyboardEvent<HTMLDivElement>) {
  const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('[role=radio]')];
  const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
  const step = { ArrowRight: rtl ? -1 : 1, ArrowDown: 1, ArrowLeft: rtl ? 1 : -1, ArrowUp: -1 }[event.key];
  let next: number;
  if (step !== undefined) next = (at + step + buttons.length) % buttons.length;
  else if (event.key === 'Home') next = 0;
  else if (event.key === 'End') next = buttons.length - 1;
  else return;
  event.preventDefault(); buttons[next]?.focus(); buttons[next]?.click();
}

export default function AgentLookDialog({ target, close }: { target: AgentLookTarget; close: () => void }) {
  const saved = agentChoiceOf(target.id);
  const [mode, setMode] = useState<'character' | 'emoji'>(saved?.startsWith('emoji:') ? 'emoji' : 'character');
  const [character, setCharacter] = useState<AgentChoice>(saved?.startsWith('character:') ? saved : 'character:kind');
  const [emoji, setEmoji] = useState<AgentChoice>(saved?.startsWith('emoji:') ? saved : `emoji:${characterForKind(target.kind).id}`);
  const [general, setGeneral] = useState(!saved);
  const [dirty, setDirty] = useState(false);
  const [keyboard, setKeyboard] = useState(false);
  const id = useId();
  const readIssue = useAgentLooksIssue();
  const [saveIssue, setSaveIssue] = useState<LookIssue>();
  useEffect(() => setSaveIssue(undefined), [readIssue]);
  const issue = readIssue ?? saveIssue;
  const draft: AgentChoice | '' = general ? '' : mode === 'character' ? character : emoji;
  const ownKind = characterForKind(target.kind);
  const label = general ? t('look-choice-inherit') : draft === 'character:kind' ? t('look-choice-own')
    : mode === 'character' ? t(`look-choice-${draft.slice(10)}`) : characterForId(draft.slice(6))?.emoji ?? '';
  const characters: AgentChoice[] = ['character:kind', ...PICKER_CHARACTERS.map(value => `character:${value}` as AgentChoice)];
  const characterAt = general ? 0 : Math.max(0, characters.indexOf(character));
  const emojiAt = general ? 0 : Math.max(0, CHARACTER_IDS.findIndex(value => emoji === `emoji:${value}`));
  const choose = (choice: AgentChoice) => { setSaveIssue(undefined); setDirty(true); setGeneral(false); if (mode === 'character') setCharacter(choice); else setEmoji(choice); };
  return <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog agent-choice-dialog" data-agent-choice-dialog="" aria-describedby={`${id}-scope`}
        onCloseAutoFocus={target.returnFocus ? event => restoreDialogFocus(event, target.returnFocus) : undefined}
        onKeyDownCapture={() => setKeyboard(true)} onPointerDownCapture={() => setKeyboard(false)}>
        <form className="agent-choice-form" onSubmit={event => {
          event.preventDefault();
          if (!dirty || setAgentChoice(target.id, draft)) close();
          else setSaveIssue(agentLooksWriteIssue() ?? 'unavailable');
        }}>
          <Dialog.Title className="kit-dialog__title">{t('look-choice-title', { name: visible(target.name) })}</Dialog.Title>
          <Dialog.Description id={`${id}-scope`} className="agent-choice-note" data-agent-choice-scope="">{t('look-choice-scope')}</Dialog.Description>
          <div className="agent-choice-preview" style={{ '--avatar': target.accent } as CSSProperties}>
            <span className="agent-choice-sizes" aria-hidden>{(['s', 'm', 'l'] as const).map(size => <AgentAvatar key={size} size={size} kind={target.kind} accent={target.accent} choice={draft} />)}</span>
            <span className={!general && mode === 'emoji' ? 'sr-only' : undefined} role="status" aria-live="polite">{label}</span>
          </div>
          <SegmentedControl<'character' | 'emoji'> items={[{ value: 'character', label: t('look-choice-character') }, { value: 'emoji', label: t('look-choice-emoji') }]}
            value={mode} label={t('look-choice-mode')} describedBy={keyboard ? `${id}-keys` : undefined}
            onChange={next => { if (next === mode) return; setSaveIssue(undefined); setDirty(true); setMode(next); setGeneral(false); }} />
          {mode === 'character' ? <div key="character" ref={showChosen} role="radiogroup" aria-label={t('look-choice-character')} aria-describedby={keyboard ? `${id}-keys` : undefined} className="agent-choice-palette" data-agent-choice-characters="" onKeyDown={move}>
            <button type="button" className="agent-choice-kind" role="radio" aria-checked={!general && character === 'character:kind'} tabIndex={characterAt === 0 ? 0 : -1}
              onClick={() => choose('character:kind')}>
              <span className="agent-choice-art agent-choice-art--small" aria-hidden style={art(ownKind.svg)} />{t('look-choice-own')}
            </button>
            <div className="agent-choice-characters">
              {PICKER_CHARACTERS.map((value, index) => {
                const entry = characterForId(value);
                if (!entry) return null;
                return <button type="button" key={value} role="radio" className="agent-choice-option" aria-checked={!general && character === `character:${value}`}
                  tabIndex={characterAt === index + 1 ? 0 : -1} onClick={() => choose(`character:${value}`)}>
                  <span className="agent-choice-art" aria-hidden style={art(entry.svg)} /><span className="agent-choice-label">{t(`look-choice-${value}`)}</span>
                </button>;
              })}
            </div>
          </div> : <div key="emoji" ref={showChosen} role="radiogroup" aria-label={t('look-choice-emoji')} aria-describedby={keyboard ? `${id}-keys` : undefined} className="agent-choice-palette agent-choice-emojis" data-agent-choice-emojis="" onKeyDown={move}>
            {CHARACTER_IDS.map((value, index) => <button type="button" role="radio" className="agent-choice-emoji" key={value} aria-checked={!general && emoji === `emoji:${value}`}
              tabIndex={emojiAt === index ? 0 : -1} onClick={() => choose(`emoji:${value}`)}>{characterForId(value)?.emoji}</button>)}
          </div>}
          <p id={`${id}-keys`} className="agent-choice-keys" data-agent-choice-keys={keyboard ? '' : undefined} aria-hidden={!keyboard}
            style={{ visibility: keyboard ? 'visible' : 'hidden' }}>{t('look-choice-keys')}</p>
          <div className="agent-choice-general"><Button aria-pressed={general} onClick={() => { setSaveIssue(undefined); setDirty(true); setGeneral(true); }}>{t('look-choice-general')}</Button></div>
          {issue && <p role="alert" className="agent-choice-note">{t(`look-choice-${issue}`)}</p>}
          <div className="agent-choice-actions"><Button onClick={close}>{t('layout-cancel')}</Button><Button type="submit" variant="primary" disabled={!!readIssue}>{t('layout-save')}</Button></div>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
