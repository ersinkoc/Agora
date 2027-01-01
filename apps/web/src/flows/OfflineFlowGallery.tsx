import { t } from '../i18n';
import { GALLERY_NOW } from '../components/PanelGallery';
import type { BoardModel } from '../net/view';
import { teamKey } from '../net/team';
import { FlowContext, type FlowSource } from './flowSource';
import { fixedFlowSource, DEMO_FLOW_SHA } from './flowDemo';
import { FlowPage } from './FlowPage';
import { FlowCardStep, FlowRunLine } from './FlowBoard';

const projectId = 'offline-flow-gallery';
const key = teamKey(projectId, 'sample-laptop');
const run = { name: 'lead-dev-review', sha: DEMO_FLOW_SHA, stepId: 'tests', state: 'running' as const, loopCount: 0 };
const board: BoardModel = {
  projectId, project: run.name, writer: { id: 'sample-laptop', name: 'Laptop' }, reviewEnabled: true,
  folders: [], leases: [], tasks: [{ id: 'sample-card', taskId: 'task-1', title: 'Review the labels', status: 'claimed', owner: 'Builder', flowRun: run }],
};
const source: FlowSource = {
  ...fixedFlowSource(key, GALLERY_NOW, { projectId }),
  offered: () => false,
  lastKnown: at => at === key ? 'offline' : undefined,
  machines: () => [{ id: 'sample-laptop', name: 'Laptop', online: false, choice: 'off' }],
};

/** A dedicated route so a visual check does not change the main gallery's navigation state. */
export function OfflineFlowGallery() {
  return <main className="mx-auto grid min-w-0 max-w-6xl gap-6 p-3" data-offline-flow-gallery>
    {(['dark', 'light'] as const).map(theme => <section key={theme} className="theme-panel min-w-0" data-theme={theme}>
      <h2>{t(`theme-${theme}`)}</h2>
      <FlowContext.Provider value={source}>
        <div className="mb-3 grid min-w-0 gap-1 rounded-m border border-line bg-surface-raised p-3" data-offline-flow-card>
          <FlowRunLine flowKey={key} run={run} /><FlowCardStep flowKey={key} run={run} />
        </div>
        <FlowPage board={board} phone />
      </FlowContext.Provider>
    </section>)}
  </main>;
}
