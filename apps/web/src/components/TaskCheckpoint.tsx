// ADR-0156 slice 3 (t-3205 S9): a held task's checkpoint in its details, and the owner's **Hand on at checkpoint…**. The summary is the
// holder's own words: shown as plain text, never as markup or a link. The hand-on is offered by the card's board (a machine's own board
// takes it; the shared board takes it where the hub lists `task.transfer.shared.v1`, S8b, and shows it as not available yet otherwise),
// never by the hub's word alone (agora-ac N1). On the shared board the target may run on any connected machine that takes it.
import { useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { sharesName } from '../model';
import type { BoardEditApi } from '../net/boardEdit';
import { visible } from '../net/hidden';
import { endHandOn, startHandOn } from '../net/handingOn';
import { hubNow } from '../net/hubClock';
import { handOnError, handOnOf, handOnTargets, newTransferId, shortCommit, transferRequest, type Checkpoint, type TransferRecord } from '../net/taskTransfer';
import { when } from '../net/time';
import { visibleText } from '../net/untrustedText';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { GiveContext } from './GiveTask';
import { Button, roleWords, Tag } from './kit';
import { useAgentRoles } from './useAgentRole';
import { useFormerLeader } from './useFormerLeader';

const num = (v: unknown) => Number(v ?? 0);
const at = (ms: number, now: number) => ms > 0 && ms < 8.64e15 ? when(ms, now) : '';

/** A node board names its agents without their machine; the window's agents are keyed with it. */
const agentKey = (id: string, writer: string | undefined) => !id || id.includes('/') || !writer ? id : `${writer}/${id}`;

function CheckLine({ checkpoint, now }: { checkpoint: Checkpoint; now: number }) {
  const check = checkpoint.check;
  if (!check) return <p className="m-0 text-sm text-muted">{t('board-checkpoint-unchecked')}</p>;
  const args = { machine: visible(check.nodeId ?? ''), missing: visible(check.missing ?? ''), when: at(num(check.checkedAtMs), now) };
  const key = check.reach === 1 ? (checkpoint.leasesReleased ? 'board-checkpoint-check-reachable' : 'board-checkpoint-check-reachable-held')
    : check.reach === 2 ? 'board-checkpoint-check-not-reachable' : 'board-checkpoint-check-not-checked';
  return <p className={`m-0 text-sm ${check.reach === 2 ? 'text-danger' : 'text-muted'}`}>{t(key, args)}</p>;
}

function Moved({ record, nameOf, now, former }: { record: TransferRecord; nameOf: (id: string) => string; now: number; former: (leader: string) => boolean }) {
  const leader = record.by?.startsWith('leader:') ? record.by.slice('leader:'.length) : undefined;
  const args = { from: visible(nameOf(record.fromAgentId ?? '')), to: visible(nameOf(record.toAgentId ?? '')), when: at(num(record.atMs), now) };
  return <p className="m-0 text-sm text-muted">{leader
    ? t('board-checkpoint-moved-leader', { ...args, leader: visible(nameOf(leader)), former: former(leader) ? 'yes' : 'no' })
    : t('board-checkpoint-moved-owner', args)}</p>;
}

export function CheckpointSection({ board, task, transfer, transferShared, onMoved }: {
  board: BoardModel;
  task: BoardTaskModel & { taskId: string };
  transfer?: BoardEditApi['transfer'];
  transferShared?: boolean;
  onMoved: () => void;
}) {
  const give = useContext(GiveContext);
  const [open, setOpen] = useState(false);
  const roles = useAgentRoles();
  const former = useFormerLeader(board);
  const [target, setTarget] = useState('');
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<{ key: string; args?: Record<string, string> }>();
  const [done, setDone] = useState<{ key: string; agent: string }>();
  // The claim the confirmation was opened at: a card that moved on since is not handed on from what the person read.
  const [openClaim, setOpenClaim] = useState<number>();
  // One hand-on's id while its confirmation is open, per target: a retry after a lost answer repeats the very same request.
  const attempt = useRef<{ id: Uint8Array; target: string } | undefined>(undefined);
  const busy = useRef(false);
  const gen = useRef(0);
  const canTransfer = !!transfer;
  useEffect(() => {
    gen.current += 1;
    busy.current = false;
    attempt.current = undefined;
    setOpen(false);
    setTarget('');
    setPending(false);
    setProblem(undefined);
    setDone(undefined);
    setOpenClaim(undefined);
    return () => {
      gen.current += 1;
      busy.current = false;
    };
  }, [board.projectId, task.taskId, canTransfer]);
  const writer = board.writer?.id;
  const { checkpoint, lastTransfer } = task;
  const handOn = handOnOf(task, writer, !!transfer, !!transferShared);
  if (!checkpoint && !lastTransfer && task.status !== 'claimed' && !done) return null;

  const now = hubNow();
  const nameOf = (id: string) => give?.agents.find(agent => agent.id === agentKey(id, writer))?.name ?? id;
  // A machine's name, with its id after it where two machines share the name (the person picks between them here).
  const machineName = (id: string) => {
    const m = give?.machines.find(x => x.id === id);
    if (!m) return id;
    return sharesName(m, give?.machines ?? []) ? t('machine-name-id', { name: m.name, id: m.id }) : m.name;
  };
  const targets = handOn === 'offer'
    ? handOnTargets(give?.agents ?? [], board.projectId, writer, agentKey(task.ownerId ?? '', writer), writer ? undefined : give?.transferNodes)
    : [];
  const chosen = targets.find(agent => agent.id === target) ?? targets[0];
  const claim = num(checkpoint?.claimRevision);
  const claimChanged = open && openClaim !== undefined && openClaim !== claim;

  const send = async () => {
    if (busy.current || !transfer || handOn !== 'offer' || !checkpoint || !chosen || openClaim === undefined || claimChanged) return;
    if (attempt.current?.target !== chosen.id) attempt.current = { id: newTransferId(), target: chosen.id };
    const request = transferRequest(board.projectId, task.taskId, writer, { ...checkpoint, claimRevision: openClaim }, chosen, attempt.current.id);
    if (!request) { setProblem({ key: 'handon-target-gone' }); return; }
    const mine = gen.current;
    busy.current = true;
    setPending(true);
    setProblem(undefined);
    // The status bar's work in progress while the hub and the other machine work on it (t-4140); one entry per hand-on id.
    const key = [...attempt.current.id].map((b) => b.toString(16).padStart(2, '0')).join('');
    startHandOn({ key, task: task.title, machine: machineName(chosen.machineId ?? chosen.machine), projectId: board.projectId, startedMs: Date.now() });
    try {
      const result = await transfer(request);
      if (gen.current !== mine) return;
      setDone({ key: result.replayed ? 'handon-replayed' : 'handon-done', agent: chosen.name });
      setOpen(false);
      attempt.current = undefined;
      onMoved();
    } catch (error) {
      if (gen.current !== mine) return;
      const said = handOnError(error);
      setProblem(said.args?.machine ? { ...said, args: { ...said.args, machine: visible(machineName(said.args.machine)) } } : said);
    } finally {
      endHandOn(key);
      if (gen.current === mine) {
        busy.current = false;
        setPending(false);
      }
    }
  };

  return <section className="grid gap-2" aria-labelledby={`checkpoint-${task.id}`}>
    <h3 id={`checkpoint-${task.id}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('board-checkpoint-title')}</h3>
    {checkpoint ? <>
      <p className="m-0 text-sm text-muted">{t('board-checkpoint-by', { agent: visible(nameOf(checkpoint.holderAgentId ?? task.ownerId ?? '')),
        when: at(num(checkpoint.writtenAtMs), now) })}</p>
      {checkpoint.summary && <blockquote dir="auto" className="m-0 whitespace-pre-wrap rounded-s border border-edge bg-surface-1 px-3 py-2 text-body wrap-anywhere">
        {visibleText(checkpoint.summary)}</blockquote>}
      <dl className="m-0 grid grid-cols-[auto_1fr] items-baseline gap-x-3 gap-y-1 text-sm">
        {!!checkpoint.commits?.length && <>
          <dt className="text-muted">{t('board-checkpoint-commits')}</dt>
          <dd className="m-0 flex flex-wrap gap-1">{checkpoint.commits.map(commit =>
            <span key={commit} title={visible(commit)} dir="ltr"><Tag mono>{visible(shortCommit(commit))}</Tag></span>)}</dd>
        </>}
        {checkpoint.branch && <>
          <dt className="text-muted">{t('board-checkpoint-branch')}</dt>
          <dd className="m-0" dir="ltr"><Tag mono>{visible(checkpoint.branch)}</Tag></dd>
        </>}
        {!!checkpoint.paths?.length && <>
          <dt className="text-muted">{t('board-checkpoint-files')}</dt>
          <dd className="m-0 flex flex-wrap gap-1">{checkpoint.paths.map(path => <span key={path} dir="ltr"><Tag mono>{visible(path)}</Tag></span>)}</dd>
        </>}
      </dl>
      <CheckLine checkpoint={checkpoint} now={now} />
    </> : task.status === 'claimed' && <p className="m-0 text-sm text-muted">{t('board-checkpoint-none')}</p>}
    {lastTransfer && <Moved record={lastTransfer} nameOf={nameOf} now={now} former={former} />}
    {done && <p role="status" className="m-0 text-sm">{t(done.key, { agent: visible(done.agent) })}</p>}
    {problem && <p role="alert" className="m-0 text-sm text-danger">{t(problem.key, problem.args)}</p>}
    {handOn === 'shared-not-yet' && <div className="grid gap-1 justify-items-start">
      <Button size="sm" disabled aria-describedby={`handon-${task.id}`}>{t('handon-open')}</Button>
      <p id={`handon-${task.id}`} className="m-0 text-caption text-muted">{t('handon-shared-not-yet')}</p>
    </div>}
    {handOn === 'offer' && !open && <div>
      <Button size="sm" disabled={pending} onClick={() => { setOpen(true); setOpenClaim(claim); setProblem(undefined); setDone(undefined); attempt.current = undefined; }}>
        {t('handon-open')}</Button>
    </div>}
    {handOn === 'offer' && open && checkpoint && <div className="grid gap-2 rounded-m border border-edge bg-surface-1 p-3">
      {targets.length === 0 ? <p className="m-0 text-sm">{writer
        ? t('handon-no-targets', { machine: visible(board.writer?.name ?? '') })
        : t('handon-no-targets-shared')}</p> : <>
        <label className="grid gap-1 text-sm font-medium">{t('handon-target')}
          <select className="min-h-11 rounded-s border border-input-line bg-input px-2" value={chosen?.id ?? ''} disabled={pending}
            onChange={event => { setTarget(event.target.value); attempt.current = undefined; }}>
            {/* t-5806: each agent's team role after its name (an option shows only text). */}
            {targets.map(agent => <option key={agent.id} value={agent.id}>{[writer ? visible(agent.name)
              : t('handon-target-on', { agent: visible(agent.name), machine: visible(machineName(agent.machineId ?? '')) }),
            roleWords(roles.get(agent.id)?.role, roles.get(agent.id)?.away)].filter(Boolean).join(' · ')}</option>)}
          </select>
        </label>
        <p className="m-0 text-sm">{t(claimChanged ? 'board-task-claim-changed' : 'handon-confirm', {
          agent: visible(chosen?.name ?? ''), holder: visible(nameOf(task.ownerId ?? '')) })}</p>
        <p className="m-0 text-sm text-muted">{t('handon-goes-with', {
          commits: String(checkpoint.commits?.length ?? 0), branch: visible(checkpoint.branch || '—') })}</p>
        <p className="m-0 text-sm text-muted">{t('handon-stays')}</p>
        {pending && <p role="status" className="m-0 text-sm text-muted">{t('handon-pending')}</p>}
      </>}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={pending} onClick={() => { setOpen(false); attempt.current = undefined; }}>{t('give-cancel')}</Button>
        {targets.length > 0 && !claimChanged && <Button size="sm" variant="primary" disabled={pending} onClick={() => void send()}>
          {t('handon-confirm-button')}</Button>}
      </div>
    </div>}
  </section>;
}
