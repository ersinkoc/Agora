// Jobs' shared stylesheet is loaded with this wrapper, before either Jobs script is needed.
import { Suspense, type ComponentProps, type ComponentType } from 'react';
import { t } from '../i18n';
import { JOB_CAPABILITY, jobsInOrder } from '../net/jobs';
import { PartBoundary } from './UpdatedNotice';
import { jobPart } from './JobPart';
import { pageLeaving } from '../net/preloadError';
import './machineJobs.css';

type Props = ComponentProps<typeof import('./MachineJobs').MachineJobs>;
const load = () => import('./MachineJobs');
let ready: ComponentType<Props> | undefined;
let loading: Promise<unknown> | undefined;
const fetched = async () => {
  const module = await load();
  if (pageLeaving()) throw new Error('the Jobs load ended while leaving');
  const View = module?.MachineJobs;
  if (!View) throw new Error('the Jobs part loaded as an empty module');
  ready = View;
  return { default: View };
};
const LazyMachineJobs = jobPart(fetched);
const LazyFleetJobs = jobPart(() => import('./FleetJobs').then(module => ({ default: module?.FleetJobs })));

export function FleetJobs(props: ComponentProps<typeof import('./FleetJobs').FleetJobs>) {
  return <PartBoundary><Suspense fallback={<p role="status" className="text-muted">{t('machine-jobs-page-loading')}</p>}><LazyFleetJobs {...props} /></Suspense></PartBoundary>;
}

/** A failed or empty prefetch is caught and retryable; opening Jobs owns its local failure and retry. */
export function preloadMachineJobs(): void {
  loading ??= fetched().then(() => {}).catch(() => { loading = undefined; });
}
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
