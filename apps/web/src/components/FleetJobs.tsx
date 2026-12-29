import { useMemo, useState } from 'react';
import { t } from '../i18n';
import { machineKey, type AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { JOB_CAPABILITY, jobsInOrder, type JobV } from '../net/jobs';
import { agoWords, duration } from '../net/time';
import { machinePartHash } from '../net/paletteExtras';
import { openPlaceLink } from '../net/placeLink';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { JobRow, type JobAgent } from './MachineJobs';
import '../shell/machinesPages.css';

interface Entry { machine: MachineModel; job: JobV }
const keyOf = ({ machine, job }: Entry) => JSON.stringify([machine.id, job.id]);
const tie = (a: Entry, b: Entry) => a.machine.name.localeCompare(b.machine.name) || a.machine.id.localeCompare(b.machine.id) || a.job.id.localeCompare(b.job.id);

/** The same held jobs and the same row actions as a machine's page. A lost link freezes the received facts, never ends a job. */
export function FleetJobs({ machines, agents, now, live, onOpenMachine }: { machines: readonly MachineModel[]; agents: readonly AgentTileModel[]; now: number; live: boolean; onOpenMachine?: (id: string) => void }) {
  const [endedOpen, setEndedOpen] = useState(false);
  const groups = useMemo(() => {
    const running: Entry[] = [], waiting: Entry[] = [], ended: Entry[] = [];
    for (const machine of machines) {
      const sorted = jobsInOrder(machine.jobs ?? []);
      running.push(...sorted.running.map(job => ({ machine, job })));
      waiting.push(...sorted.waiting.map(job => ({ machine, job })));
      ended.push(...sorted.ended.map(job => ({ machine, job })));
    }
    running.sort((a, b) => a.job.startedMs - b.job.startedMs || tie(a, b));
    waiting.sort((a, b) => (a.job.position ?? Infinity) - (b.job.position ?? Infinity) || a.job.submittedMs - b.job.submittedMs || tie(a, b));
    ended.sort((a, b) => b.job.endedMs - a.job.endedMs || tie(a, b));
    return { running, waiting, ended };
  }, [machines]);
  const byMachine = useMemo(() => {
    const result = new Map<string, Map<string, AgentTileModel>>();
    for (const agent of agents) {
      const node = machineKey(agent);
      let held = result.get(node);
      if (!held) { held = new Map(); result.set(node, held); }
      held.set(agent.id, agent);
    }
    return result;
  }, [agents]);
  const row = ({ machine: m, job }: Entry) => {
    const onMachine = byMachine.get(m.id);
    const who = onMachine?.get(`${m.id}/${job.agentId}`) ?? onMachine?.get(job.agentId);
    const resolve: JobAgent = () => who && { name: visible(who.name), href: `#/agent/${encodeURIComponent(who.id)}` };
    const connected = live && m.online;
    const available = connected && !!m.capabilities?.includes(JOB_CAPABILITY);
    const heard = Math.max(m.lastSeenMs, job.submittedMs, job.startedMs, job.endedMs, job.use?.atMs ?? 0);
    const sampleTime = connected ? now : Math.min(now, heard);
    const held = !connected ? (m.lastSeenMs > 0 ? t('machine-jobs-page-held', { when: agoWords(m.lastSeenMs, now) }) : t('machine-jobs-page-held-unknown'))
      : !available ? t('machine-jobs-page-unavailable') : undefined;
    return <JobRow key={keyOf({ machine: m, job })} node={m.id} job={job} now={sampleTime} agent={resolve} readOnly={!available}
      context={<span className="machine-jobs-page__context" data-job-machine={m.id} data-job-stale={!connected || undefined}>
        <a href={machinePartHash(m.id, 'overview')} onClick={event => openPlaceLink(event, onOpenMachine ? () => onOpenMachine(m.id) : undefined)}>{visible(m.name)}</a>
        {who?.project && <span title={t('machine-jobs-page-agent-project')}>
          {who.projectId ? <a href={`#/projects/${encodeURIComponent(who.projectId)}`}><Icon name="folder" />{visible(who.project)}</a> : <span>{visible(who.project)}</span>}
        </span>}
        {job.cpuMs > 0 && <span>{t('machine-jobs-cpu-time', { time: duration(job.cpuMs) })}</span>}
        {held && <span className="machine-jobs-page__held">{held}</span>}
      </span>} />;
  };
  const section = (kind: 'running' | 'waiting') => <section aria-labelledby={`fleet-jobs-${kind}`}>
    <h2 className="machine-pages__heading" id={`fleet-jobs-${kind}`}>{t(`machine-jobs-page-${kind}`)}<span className="kit-count">{groups[kind].length}</span></h2>
    {groups[kind].length ? <ul className="machine-jobs__list">{groups[kind].map(row)}</ul> : <p className="machine-pages__empty">{t(`machine-jobs-page-no-${kind}`)}</p>}
  </section>;
  return <div className="machine-jobs machine-pages machine-jobs-page" data-fleet-jobs>
    {!live && <p className="machine-pages__note" role="status">{t('machine-jobs-page-disconnected')}</p>}
    {section('running')}{section('waiting')}
    <section>
      <button type="button" className="kit-group machine-jobs-page__fold" aria-expanded={endedOpen} aria-controls={endedOpen ? 'fleet-jobs-ended' : undefined}
        data-fleet-jobs-ended onClick={() => setEndedOpen(open => !open)}>
        <span className="kit-group__label">{t('machine-jobs-ended')}</span><span className="kit-count">{groups.ended.length}</span>
        <Icon name="chevron" className={`size-3.5 rtl:rotate-180 ${endedOpen ? 'rotate-90!' : ''}`} />
      </button>
      {endedOpen && <div id="fleet-jobs-ended">{groups.ended.length ? <ul className="machine-jobs__list">{groups.ended.map(row)}</ul> : <p className="machine-pages__empty">{t('machine-jobs-page-no-ended')}</p>}</div>}
    </section>
  </div>;
}
