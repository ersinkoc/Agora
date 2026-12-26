// Group titles: how the heads of the Agents list's groups look, for all groupings or for each, and the colours of the kinds of agent
// and of the states.
// A choice shows in the list at once and is kept on this device. Opened from the card designs, so it is loaded only then.
import { agentKindOf, GROUP_BYS, STATE_GROUPS } from '../net/fleet';
import { chooseGroupLook, chooseHeadColour, chooseTitleLook, kindColours, TITLE_LOOKS, titleLook, useGroupTitles, type TitleLook } from '../net/groupTitles';
import type { MachineColour } from '../net/machineColour';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { AgentTileModel } from '../model';
import { ColourSwatches } from './ColourChoice';
import { GROUP_WORD } from './GroupByControl';
import { titleProps, TitleMark } from './GroupTitle';
import { Icon } from './Icon';
import * as Dialog from './kit/Dialog';

const looks: readonly TitleLook[] = ['classic', ...TITLE_LOOKS];
const word = (look: TitleLook) => t(look === 'classic' ? 'cards-classic' : `cards-title-${look}`);

export default function GroupTitles({ agents, close }: { agents: readonly AgentTileModel[]; close: () => void }) {
  const titles = useGroupTitles();
  const kinds = [...new Set(agents.map(agentKindOf))].filter(Boolean).sort();
  const colours = kindColours(kinds, titles);
  return <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog card-states" aria-describedby={undefined} data-group-titles="">
        <div className="flex items-center justify-between">
          <Dialog.Title className="kit-dialog__title">{t('cards-titles')}</Dialog.Title>
          <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('pair-window-close')}><Icon name="close" /></button></Dialog.Close>
        </div>
        <div className="grid min-w-0 grid-cols-1 content-start gap-3 overflow-auto p-1">
          <div role="group" aria-label={t('cards-titles')} className="group-title__looks">
            {looks.map(look => <button key={look} type="button" className="card-choice-main" data-title-choice={look}
              aria-pressed={titles.all === look} onClick={() => chooseTitleLook(look)}>
              <span aria-hidden className="ide-group block" {...titleProps(look, 'teal')}>
                <span className="ide-group__head flex items-center gap-2 px-2">
                  {look !== 'classic' && <TitleMark by="project" groupKey="" />}
                  <span className="truncate font-semibold" data-group-name="">{word(look)}</span>
                </span>
              </span>
              <span className="sr-only">{word(look)}</span>
            </button>)}
          </div>
          <div className="grid grid-cols-2 gap-2">
            {GROUP_BYS.map(by => <label key={by}>{t(GROUP_WORD[by])}
              <select data-title-group={by} value={titles.byGroup[by] ?? ''} onChange={e => chooseGroupLook(by, (e.target.value || undefined) as TitleLook | undefined)}>
                <option value="">{t('cards-default', { name: word(titles.all) })}</option>
                {looks.map(look => <option key={look} value={look}>{word(look)}</option>)}
              </select>
            </label>)}
          </div>
          {titleLook(titles, 'kind') !== 'classic' && kinds.map(kind => <Row key={kind} of="kindColours" id={kind} name={visible(kind)}
            colour={colours.get(kind)} chosen={Object.hasOwn(titles.kindColours, kind)} />)}
          {titleLook(titles, 'state') !== 'classic' && STATE_GROUPS.map(state => <Row key={state} of="stateColours" id={state}
            name={t(state === 'failed' ? 'fleet-failed' : `state-${state}`)} colour={titles.stateColours[state]} chosen={state in titles.stateColours} />)}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** The colour of one kind's or state's head. A state without a choice has its mark's colour, so no swatch is on. */
function Row({ of, id, name, colour, chosen }: { of: 'kindColours' | 'stateColours'; id: string; name: string; colour?: MachineColour; chosen: boolean }) {
  const label = t('project-colour', { name });
  return <div className="machine-colour" role="radiogroup" aria-label={label} {...{ [of === 'kindColours' ? 'data-kind-colour' : 'data-state-colour']: id }}>
    <span className="min-w-0 flex-1 truncate">{label}</span>
    <ColourSwatches label={label} colour={colour} chosen={chosen} choose={c => chooseHeadColour(of, id, c)} />
  </div>;
}
