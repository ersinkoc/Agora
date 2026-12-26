// Group titles: how the heads of the Agents list's groups look, for all groupings or for each, and the colours of the kinds of agent.
// A choice shows in the list at once and is kept on this device. Opened from the card designs, so it is loaded only then.
import { agentKindOf, GROUP_BYS } from '../net/fleet';
import { chooseGroupLook, chooseKindColour, chooseTitleLook, kindColours, TITLE_LOOKS, titleLook, useGroupTitles, type TitleLook } from '../net/groupTitles';
import { MACHINE_COLOURS, machineColourVar } from '../net/machineColour';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { AgentTileModel } from '../model';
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
              <span aria-hidden className="ide-group block" {...titleProps(look, machineColourVar('teal'))}>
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
          {titleLook(titles, 'kind') !== 'classic' && kinds.map(kind => {
            const label = t('project-colour', { name: visible(kind) });
            return <div key={kind} className="machine-colour" role="radiogroup" aria-label={label} data-kind-colour={kind}>
              <span className="min-w-0 flex-1 truncate">{label}</span>
              {MACHINE_COLOURS.map(c => <button key={c} type="button" role="radio" aria-checked={c === colours.get(kind)} title={t(`theme-agent-colour-${c}`)}
                aria-label={t(`theme-agent-colour-${c}`)} className="machine-colour__swatch" data-colour={c} onClick={() => chooseKindColour(kind, c)}>
                <span aria-hidden style={{ background: machineColourVar(c) }} />
              </button>)}
            </div>;
          })}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
