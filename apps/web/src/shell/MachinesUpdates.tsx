import type { ReactNode } from 'react';
import { t } from '../i18n';
import './machinesPages.css';

/** Presentation only. NetworkView retains the update data, commands, confirmations and return-focus owners. */
export function MachinesUpdates({ machineRows, agentRows, fleetAction, agentsAction, stale = false }: {
  machineRows: ReactNode; agentRows: ReactNode; fleetAction?: ReactNode; agentsAction?: ReactNode; stale?: boolean;
}) {
  return <div className="machine-pages machine-updates-page" data-fleet-updates>
    {stale && <p className="machine-pages__note machine-updates-page__stale" role="status">{t('machine-updates-page-held')}</p>}
    <section aria-labelledby="fleet-machine-updates-title">
      <h2 className="machine-pages__heading" id="fleet-machine-updates-title">{t('machine-updates-page-machines')}{fleetAction}</h2>
      <p className="machine-updates-page__intro">{t('machine-updates-page-machines-hint')}</p>
      <div className="machine-updates-page__rows">{machineRows}</div>
    </section>
    <section aria-labelledby="fleet-agent-updates-title">
      <h2 className="machine-pages__heading" id="fleet-agent-updates-title">{t('machine-updates-page-agents')}{agentsAction}</h2>
      <p className="machine-updates-page__intro">{t('machine-updates-page-agents-hint')}</p>
      <div className="machine-updates-page__rows">{agentRows}</div>
    </section>
  </div>;
}
