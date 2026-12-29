import { t } from '../i18n';
import { DetailTabs } from '../components/kit';
import { ALL_MACHINES_TABS, ALL_MACHINES_TAB_KEYS, type AllMachinesTab } from './machineItem';
import { openPlaceLink } from '../net/placeLink';

export function MachinesTabs({ current, onSelect, href, healthKey = 'machine-list-all', includeFleet = true }: {
  current: AllMachinesTab; onSelect?: (tab: AllMachinesTab) => void; href?: (tab: AllMachinesTab) => string; healthKey?: string; includeFleet?: boolean;
}) {
  const bar = <DetailTabs label={t('shell-all-machines')} current={current} onSelect={href ? undefined : onSelect}
    tabs={ALL_MACHINES_TABS.filter(tab => includeFleet || (tab !== 'jobs' && tab !== 'updates')).map(tab => ({ id: tab, label: t(tab === 'health' ? healthKey : ALL_MACHINES_TAB_KEYS[tab]), href: href?.(tab) }))}
    attrs={tab => ({ 'data-machine-fleet-tab': tab })} />;
  return href && onSelect ? <div className="machine-fleet-tabs" onClick={event => {
    const link = (event.target as Element).closest<HTMLAnchorElement>('a[data-machine-fleet-tab]');
    const tab = link?.dataset.machineFleetTab;
    if (tab && (ALL_MACHINES_TABS as readonly string[]).includes(tab)) openPlaceLink(event, () => onSelect(tab as AllMachinesTab));
  }}>{bar}</div> : bar;
}
