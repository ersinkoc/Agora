import { DemoNavigation } from '../demoNavigation';
import { Renderer } from '../office/rendererPart';
import { OfficeViews, useOfficeView } from '../office/OfficeViews';
import { FleetMap } from '../components/FleetMap';
import { Suspense, useContext } from 'react';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { Icon } from '../components/Icon';
import { PreviewPane } from '../components/PreviewPane';
import { Button } from '../components/kit';
import { agentHash } from './nav';
import type { OfficeState } from '../office/Office';
import type { PanelSources } from '../layout/panels';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { PhoneShell } from './PhoneScreen';
import { MachinesTabs } from '../shell/MachinesTabs';
import { machinesTabHash } from '../shell/machineItem';

const Office = lazyPart(() => import('../office/Office'));

// The 3D Office on a phone (the maintainer's option (b), 2026-12-06): a screen with Back, from Tools. It shows where agents work and who
// needs you; its Answer opens that agent's own screen, whose cards and bar answer with the phone's guard. It answers nothing itself.
// `flat`: it opens on the flat map (the address `#/machines/map`, t-12473), for this visit only.
export function PhoneOffice({ state, onBack, loadHistory, flat = false }: { state: OfficeState; onBack: () => void; flat?: boolean; loadHistory?: PanelSources['loadHistory'] }) {
  const go = useContext(DemoNavigation);
  const [view, chooseView, showView] = useOfficeView('phone', flat);
  const title = t(view === 'map' ? 'map-panel' : 'shell-place-office');
  const back = t(flat ? 'preview-back' : 'phone-back-more');
  const toAgent = (id: string) => { go(agentHash(id)); };
  return (
    <PhoneShell label={title} waitForView navigation={flat ? <MachinesTabs current="map" href={machinesTabHash} onSelect={tab => go(machinesTabHash(tab))} /> : undefined}
      top={<>
        <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={back} title={back}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>
        <h1 className="phone-title">{title}</h1>
      </>}>
      <div className="phone-office">
        <div className="shrink-0 border-b border-line bg-surface-1 px-2 py-1">
          <OfficeViews view={view} onChange={chooseView} />
        </div>
        {view === 'map' ? <FleetMap machines={state.machines} fleet={state.fleet} messages={state.messages}
          boards={state.boards} locations={state.locations} onOpen={toAgent} /> : <PartBoundary><Suspense fallback={<div className="fleet-map fleet-map--empty" role="status">{t('office-loading')}</div>}>
          <Office Renderer={Renderer} planOnly={view === 'plan'} onShowScene={() => showView('office')} state={state} onOpen={toAgent} onHandOff={toAgent} loadHistory={loadHistory} />
        </Suspense></PartBoundary>}
      </div>
    </PhoneShell>
  );
}

export function PhonePreview({ onBack, previews, machines, agents, preferredNode }: {
  onBack: () => void;
  previews?: { state: PreviewState; actions: PreviewActions };
  machines: readonly MachineModel[];
  agents: readonly AgentTileModel[];
  preferredNode?: string;
}) {
  const title = t('preview-panel');
  return (
    <PhoneShell label={title} waitForView top={<>
      <Button variant="ghost" size="sm" onClick={onBack}><Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" />{t('preview-back')}</Button>
      <h1 className="phone-title">{title}</h1>
    </>}>
      <div className="phone-preview">
        <PreviewPane state={previews?.state} actions={previews?.actions} machines={machines} fleet={agents} preferredNode={preferredNode} />
      </div>
    </PhoneShell>
  );
}
