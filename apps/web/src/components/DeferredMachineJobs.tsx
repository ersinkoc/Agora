// A machine's Jobs (MachineJobs.tsx) in a chunk of its own (t-12050). It is loaded as soon as the window hears of a machine whose node
// offers job.v1 (`preloadMachineJobs`, from App), so it is in before a page draws jobs; drawn once it is in, with no Suspense. If a page
// draws jobs before that, its place is kept: the "Jobs" head and the rows' height, so nothing below moves when it comes (agent-272).
import { Suspense, type ComponentProps, type ComponentType } from 'react';
import { t } from '../i18n';
import { JOB_CAPABILITY, jobsInOrder } from '../net/jobs';
import { lazyPart, PartBoundary } from './UpdatedNotice';
import './machineJobs.css';

type Props = ComponentProps<typeof import('./MachineJobs').MachineJobs>;
const load = () => import('./MachineJobs');
let ready: ComponentType<Props> | undefined;
let loading: Promise<unknown> | undefined;
const LazyMachineJobs = lazyPart(() => load().then((m) => { ready = m.MachineJobs; return { default: m.MachineJobs }; }));
const LazyFleetJobs = lazyPart(() => import('./FleetJobs').then(module => ({ default: module.FleetJobs })));

/** The global Jobs page shares the existing row/actions chunk, loaded only when this page is opened. */
export function FleetJobs(props: ComponentProps<typeof import('./FleetJobs').FleetJobs>) {
  return <PartBoundary><Suspense fallback={<p role="status" className="text-muted">{t('machine-jobs-page-loading')}</p>}><LazyFleetJobs {...props} /></Suspense></PartBoundary>;
}

/** Loads the Jobs view once, ahead of its first draw; a failed load is left to the draw, which says the window was updated. */
export function preloadMachineJobs(): void {
  loading ??= load().then((m) => { ready = m.MachineJobs; }, () => { loading = undefined; });
}

/** Whether a machine draws its Jobs: its node offers job.v1, and it has jobs or is its own page (`empty`). */
const draws = ({ m, empty }: Pick<Props, 'm' | 'empty'>) => !!m.online && !!m.capabilities?.includes(JOB_CAPABILITY) && (!!empty || !!m.jobs?.length);

export function MachineJobs(props: Props) {
  if (!draws(props)) return null;
  const Ready = ready;
  if (Ready) return <Ready {...props} />;
  const { running, waiting, ended } = jobsInOrder(props.m.jobs ?? []);
  const rows = running.length + waiting.length + (ended.length ? 1 : 0);
  return <PartBoundary><Suspense fallback={<div className="machine-jobs" data-machine-jobs-loading="" aria-hidden="true">
    <div className="machine-jobs__head"><h4>{t('machine-jobs-title')}</h4></div>
    <div style={{ minHeight: `calc(${rows} * var(--machine-jobs-row, 2.75rem))` }} />
  </div>}><LazyMachineJobs {...props} /></Suspense></PartBoundary>;
}
