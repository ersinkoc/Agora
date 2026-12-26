import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { machineColourVar, type MachineColour } from '../net/machineColour';
import { buildingCounts, type OfficeBuilding, type OfficeSelection } from './model';

/** The complete directory stays usable when a campus has more buildings or floors than fit in the scene. */
export function MachineDirectory({ buildings, colours, plan, onEnter, onVisit }: {
  buildings: readonly OfficeBuilding[];
  colours: ReadonlyMap<string, MachineColour>;
  plan: boolean;
  onEnter: (building: OfficeBuilding) => void;
  onVisit: (selection: OfficeSelection) => void;
}) {
  if (!buildings.length) return null;
  return <section className="office-section office-machines">
    <h3>{t('shell-machines')} <span className="office-numeric">{buildings.length}</span></h3>
    <ul className="office-list">
      {buildings.map((entry) => {
        const { working, needsYou } = buildingCounts(entry);
        const colour = entry.online && colours.get(entry.id);
        return <li key={entry.id} data-waiting={entry.online && !!needsYou || undefined}>
          <button className="office-machine" type="button" onClick={() => onEnter(entry)}>
            <span className="office-machine-mark" style={colour ? { color: machineColourVar(colour) } : undefined}><Icon name="machine" /></span>
            <span className="office-machine-info">
              <strong dir="auto" title={visible(entry.name)}>{visible(entry.name)}</strong>
              <small>{t(entry.online ? 'machine-online' : 'machine-offline')}
                {entry.online && <> · {t('office-campus-working', { count: working })}</>}
              </small>
            </span>
            {entry.online && needsYou > 0 && <span className="office-machine-wait" title={t('office-tally-needs-you', { count: needsYou })}>
              <Icon name="bell" />{needsYou}<span className="sr-only">{t('state-needs-you')}</span>
            </span>}
            <Icon name="chevron" />
          </button>
          {plan && entry.floors.length > 0 && <div className="office-machine-projects">
            {entry.floors.map((level) => <button key={level.id} type="button"
              onClick={() => onVisit({ machine: entry.id, floor: level.id })}>
              <Icon name="folder" /><span dir="auto" title={visible(level.name)}>{visible(level.name || t('office-workspace'))}</span>
              <span className="office-numeric">{t('office-agents', { count: level.agents.length })}</span>
            </button>)}
          </div>}
        </li>;
      })}
    </ul>
  </section>;
}
