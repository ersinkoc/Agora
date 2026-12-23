import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { npmAllowCommand, npmUpdateCommand, planHolds, programHash, selfUpdateErrorKey, selfUpdateProblem, SELF_UPDATE_OUTCOME, type SelfUpdateFinished, type SelfUpdateProblem, type SelfUpdateLine, type SelfUpdatePlan } from '../net/agentSelfUpdate';
import { plainText } from '../net/agentKinds';
import { visible } from '../net/hidden';
import { when } from '../net/time';
import { Icon } from './Icon';
import { Button, CopyChip, KeyValue, Tag } from './kit';
import { isolated } from './pairChoice';
import { checkStatus } from '../net/agentSelfUpdateAll';
import { refusalSentence } from '../net/errorText';
import { SelfUpdateAllDialog } from './AgentSelfUpdateAll';

/** What running an agent's own updater asks of a machine: its plan for one kind (a check or the update; with or without its running
 *  agents), and the run of that plan (signed by this device in the caller; the answer is the machine's id for the run). */
export interface SelfUpdateActions {
  plan: (node: string, kind: string, check: boolean, allowWhileRunning: boolean) => Promise<SelfUpdatePlan>;
  start: (node: string, plan: SelfUpdatePlan) => Promise<string>;
}

/** What Settings → Agents needs to offer updates: the actions, the lines of runs going on, and how runs ended (the owner's window). */
export interface SelfUpdates {
  actions: SelfUpdateActions;
  log?: ReadonlyMap<string, SelfUpdateLine[]>;
  finished?: readonly SelfUpdateFinished[];
}

/** One agent kind the machine has, as the list shows it. */
/** One row of a machine's agent updates: the kind whose update runs, its name, and (ADR-0166 Amendment A) whether the machine would
 *  plan a check of it; `check` absent (a machine that does not say) offers Check as before. */
export interface SelfUpdateKind { kind: string; name: string; check?: boolean }

const outcomes = agora.v1.AgentVersionCheckOutcome;
const sources = agora.v1.AgentVersionSource;

function versionCheck(version?: agora.v1.IAgentVersionInfo) {
  const check = version?.lastCheck;
  switch (check?.outcome) {
    case outcomes.AGENT_VERSION_CHECK_OUTCOME_CURRENT: return 'self-update-current';
    case outcomes.AGENT_VERSION_CHECK_OUTCOME_AVAILABLE:
      if (plainText(check.offeredVersion ?? '', 40)) return 'self-update-available';
      break;
    case outcomes.AGENT_VERSION_CHECK_OUTCOME_FAILED: return 'machine-agent-check-failed';
  }
  return undefined;
}

/** The moment of a recorded check or update, or nothing when none is recorded. */
function versionTime(ms: number, now: number) {
  return ms > 0 && ms < 8.64e15 ? <time dateTime={new Date(ms).toISOString()}>{when(ms, now)}</time> : undefined;
}

export function AgentVersionEvidence({ version, seen }: { version?: agora.v1.IAgentVersionInfo; seen?: string }) {
  const installed = plainText(version?.detectedVersion ?? '', 40);
  const source = version?.source === sources.AGENT_VERSION_SOURCE_MANAGED ? 'machine-agent-source-managed'
    : version?.source === sources.AGENT_VERSION_SOURCE_PERSONAL ? 'install-personal' : undefined;
  const check = versionCheck(version);
  const now = Date.now();
  const checkedAt = versionTime(Number(version?.lastCheck?.atMs), now);
  const updatedAt = versionTime(Number(version?.lastUpdate?.atMs), now);
  // ADR-0166 item 6: the last update's versions, when the machine knows both (plain text, bounded).
  const from = plainText(version?.lastUpdate?.fromVersion ?? '', 40);
  const to = plainText(version?.lastUpdate?.toVersion ?? '', 40);
  return <div className="text-xs font-normal text-muted">
    <div>{installed ? t('machine-agent-installed-version', { version: installed }) : seen ? t('self-update-last-version', { version: seen }) : t('machine-agent-installed-unknown')}
      {source && <> · {t(source)}</>}</div>
    <div>{version && !version.lastCheck && !version.checkSupported ? t('machine-agent-no-check-support')
      : checkedAt ? <>{t('machine-agent-last-check')} {checkedAt}</> : t('machine-agent-no-check-recorded')}
      {check && <> · {t(check, { version: plainText(version?.lastCheck?.offeredVersion ?? '', 40) })}</>}</div>
    <div>{updatedAt ? <>{t('machine-agent-last-update')} {updatedAt}{from && to && <> · {t('machine-agent-update-versions', { from, to })}</>}</> : t('machine-agent-no-update-recorded')}</div>
  </div>;
}

// ADR-0166: "Update agents" on a machine that runs agents' own updaters (it offers `agent.self_update.v1`). Each agent it has can be
// checked or updated; either opens the machine's own plan for a person to read and sign. Nothing runs until then, and the machine checks
// the signed plan again before it does.
export function SelfUpdateList({ machine, kinds, actions, log, finished, versions: reports, reloadVersions, refreshing }: {
  machine: { id: string; name: string };
  kinds: readonly SelfUpdateKind[];
  actions: SelfUpdateActions;
  log: ReadonlyMap<string, SelfUpdateLine[]> | undefined;
  finished: readonly SelfUpdateFinished[];
  versions?: ReadonlyMap<string, agora.v1.IAgentVersionInfo>;
  reloadVersions?: () => void;
  refreshing?: boolean | null;
}) {
  const [open, setOpen] = useState<{ kind: SelfUpdateKind; check: boolean }>();
  const [all, setAll] = useState(false);
  const [reading, setReading] = useState(false);
  const readingRef = useRef(false);
  const [versions, setVersions] = useState(new Map<string, { version: string; program?: string; after?: string }>());
  const generation = useRef(0);
  const hasKinds = kinds.length > 0;
  useEffect(() => {
    setVersions(new Map());
    setOpen(undefined);
    setAll(false);
    return () => { generation.current++; readingRef.current = false; setReading(false); };
  }, [machine.id, hasKinds]);
  if (kinds.length === 0) return null;
  const latest = new Map<string, SelfUpdateFinished>();
  for (const result of finished) if (result.node === machine.id) latest.set(result.kind, result);
  // One plan at a time per machine. This action never signs or starts a plan.
  const versionOf = (kind: string) => {
    const last = latest.get(kind);
    const read = versions.get(kind);
    const measured = read && read.after === last?.updateId ? read.version : undefined;
    return measured ?? (last && plainText(last.to || last.from, 24));
  };
  const statusOf = (k: SelfUpdateKind) => {
    const report = reports?.get(k.kind);
    if (report) return versionCheck(report);
    const read = versions.get(k.kind);
    const last = latest.get(k.kind);
    return checkStatus(k.check, versionOf(k.kind), last, read && read.after === last?.updateId ? read.program : undefined);
  };
  const newer = kinds.some(k => statusOf(k) === 'self-update-available');
  const readVersions = async () => {
    if (readingRef.current) return;
    readingRef.current = true;
    const current = ++generation.current;
    setReading(true);
    const found = new Map<string, { version: string; program?: string; after?: string }>();
    try {
      for (const { kind } of kinds) {
        if (generation.current !== current) return;
        let version = '';
        let program: string | undefined;
        try {
          const plan = await actions.plan(machine.id, kind, false, false);
          if (generation.current !== current) return;
          const a = plan.action;
          if (a.kind === kind && !a.check && !a.allowWhileRunning && await planHolds(machine.id, plan)) {
            if (generation.current !== current) return;
            program = await programHash(a.executable);
            version = plainText(a.fromVersion, 24);
          }
        } catch { /* The other programs may still answer. */ }
        found.set(kind, { version, program, after: latest.get(kind)?.updateId });
      }
      if (generation.current === current) setVersions(found);
    } finally {
      if (generation.current === current) {
        readingRef.current = false;
        setReading(false);
      }
    }
  };
  return (
    <section className="set-kinds-add" aria-labelledby={`self-update-${machine.id}`}>
      <div className="set-kinds-add__head">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h4 id={`self-update-${machine.id}`} className="set-kinds-add__title">{t('self-update-list-title')}</h4>
          <Button size="sm" variant="ghost" disabled={reading || refreshing === true || !!open || all} onClick={reloadVersions ?? (() => void readVersions())}>
            {t(reading || refreshing ? 'self-update-reading-versions' : 'self-update-read-versions')}
          </Button>
          {/* t-5518 (1): every agent here, one after another, after one look at all the plans. */}
          {kinds.length > 1 && <Button size="sm" variant={newer ? "primary" : "secondary"} disabled={reading} onClick={() => setAll(true)}>{t('self-update-all-machine')}</Button>}
        </div>
        <p className="muted m-0">{t('self-update-list-desc')}</p>
      </div>
      {/* t-5518 step 2: on the machine's page the list scrolls with the page, not in a box of its own (no install-list height). */}
      <ul className="m-0 grid list-none gap-2 p-0">
        {kinds.map((k) => {
          const last = latest.get(k.kind);
          const version = versionOf(k.kind);
          const status = statusOf(k);
          return (
            <li key={k.kind} className="install-row flex-wrap">
              {/* A name wraps between words rather than being cut, and keeps room for a word: where the buttons' words are long (Turkish on
                  a phone), the two go under it together. */}
              <div className={`min-w-[5.5rem] flex-1 break-words font-medium${reports ? ' basis-full sm:basis-auto' : ''}`}><span>{plainText(k.name || k.kind, 40)}</span>
                {reports ? <AgentVersionEvidence version={reports.get(k.kind)} seen={version} /> : <span className="block text-xs font-normal text-muted">
                  {version === '' && <>{t('self-update-unreadable-version')} · </>}
                  {version && <>{t('self-update-last-version', { version })} · </>}
                  {status && t(status, { version: last?.latest ?? '' })}
                </span>}
              </div>
              <span className="ms-auto flex gap-2">
                {k.check !== false && <Button size="sm" variant="ghost" disabled={reading} onClick={() => setOpen({ kind: k, check: true })}>{t('self-update-check')}</Button>}
                <Button size="sm" variant={status === 'self-update-available' ? 'primary' : 'secondary'} disabled={reading} onClick={() => setOpen({ kind: k, check: false })}>{t('self-update-update')}</Button>
              </span>
            </li>
          );
        })}
      </ul>
      {open && <SelfUpdateDialog machine={machine} kind={open.kind} check={open.check} actions={actions} log={log} finished={finished}
        onClose={() => setOpen(undefined)} />}
      {all && <SelfUpdateAllDialog machines={[{ id: machine.id, name: machine.name, kinds }]} actions={actions} finished={finished}
        onClose={() => setAll(false)} />}
    </section>
  );
}

/** The machine's plan for one kind, every field the signature covers, then Check or Update; then the updater's lines and its end. */
export function SelfUpdateDialog({ machine, kind, check, actions, log, finished, onClose, initial, initialRun }: {
  machine: { id: string; name: string };
  kind: SelfUpdateKind;
  check: boolean;
  actions: SelfUpdateActions;
  log: ReadonlyMap<string, SelfUpdateLine[]> | undefined;
  finished: readonly SelfUpdateFinished[];
  onClose: () => void;
  /** The gallery: a plan to show at once, without asking a machine. */
  initial?: SelfUpdatePlan;
  /** The gallery: a run already started. */
  initialRun?: string;
}) {
  // "Update even while they run" is a new plan from the machine (its hash names the choice), never a flag flipped here.
  const [allow, setAllow] = useState(initial?.action.allowWhileRunning ?? false);
  const [plan, setPlan] = useState<SelfUpdatePlan | undefined>(initial);
  const [failure, setFailure] = useState<SelfUpdateProblem>();
  // t-6307: the npm package a refused plan names (`npm_scripts`).
  const [failurePackage, setFailurePackage] = useState('');
  const [failureAllowed, setFailureAllowed] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [updateId, setUpdateId] = useState<string | undefined>(initialRun);
  const busyRef = useRef(false);
  const startGen = useRef(0);
  const mounted = useRef(true);
  const first = useRef(true);
  useEffect(() => {
    mounted.current = true;
    startGen.current++;
    busyRef.current = false;
    setBusy(false);
    if (!first.current) setUpdateId(undefined);
    return () => { mounted.current = false; startGen.current++; busyRef.current = false; };
  }, [machine.id, kind.kind, check]);
  useEffect(() => {
    if (initial && first.current) { first.current = false; return; }
    first.current = false;
    setPlan(undefined);
    setFailure(undefined);
    setFailurePackage('');
    setFailureAllowed(undefined);
    // Only the answer to the latest question counts: an earlier one that arrives late (the agent, check or allow changed meanwhile)
    // is dropped, so the plan shown, and signed, is always the one for what is on screen.
    let stale = false;
    actions.plan(machine.id, kind.kind, check, allow).then(async (p) => {
      if (stale || !mounted.current) return;
      // A window signs only a hash it computed itself from the fields it shows, for the kind and choices it asked about.
      if (p.action.kind !== kind.kind || p.action.check !== check || p.action.allowWhileRunning !== allow || !(await planHolds(machine.id, p))) {
        if (!stale && mounted.current) setFailure('self-update-err-plan');
        return;
      }
      if (!stale && mounted.current) setPlan(p);
    }, (e: { code?: string; params?: Record<string, string> }) => {
      if (stale || !mounted.current) return;
      setFailure(selfUpdateErrorKey(e?.code, e?.params?.detail));
      setFailurePackage(e?.params?.package ?? '');
      setFailureAllowed(e?.params?.allowed);
    });
    return () => { stale = true; };
  }, [actions, machine.id, kind.kind, check, allow, initial]);
  const done = updateId ? finished.find((f) => f.node === machine.id && f.updateId === updateId) : undefined;
  const lines = updateId ? log?.get(updateId) ?? [] : [];
  const run = async () => {
    if (!plan || busyRef.current) return;
    // Signs only the plan for what is on screen now.
    if (plan.action.kind !== kind.kind || plan.action.check !== check || plan.action.allowWhileRunning !== allow) return;
    busyRef.current = true;
    const gen = ++startGen.current;
    setBusy(true);
    setFailure(undefined);
    try {
      const id = await actions.start(machine.id, plan);
      if (mounted.current && startGen.current === gen) setUpdateId(id);
    } catch (e) {
      if (mounted.current && startGen.current === gen) setFailure(selfUpdateProblem(e));
    } finally {
      if (startGen.current === gen) {
        busyRef.current = false;
        if (mounted.current) setBusy(false);
      }
    }
  };
  const a = plan?.action;
  const agent = plainText(kind.name || kind.kind, 40);
  const facts = a ? [
    { label: t('self-update-fact-agent'), value: agent },
    { label: t('self-update-fact-program'), value: <bdi title={a.executable}>{plainText(a.executable, 80)}</bdi>, mono: true },
    { label: t('self-update-fact-runs'), value: <bdi>{plainText(a.argv.join(' '), 120)}</bdi>, mono: true },
    { label: t('self-update-fact-version'), value: a.fromVersion ? plainText(a.fromVersion, 24) : t('self-update-fact-version-unknown'), mono: !!a.fromVersion },
  ] : [];
  const running = plan?.running.length ?? 0;
  const ended = done ? selfUpdateEnded(done, agent) : '';
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="self-update-explain"
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onInteractOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog install-dialog">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                {t(check ? 'self-update-title-check' : 'self-update-title', { agent, name: isolated(machine.name) })}
              </Dialog.Title>
              <p id="self-update-explain" className="muted m-0">{t('self-update-explain')}</p>
            </div>
          </div>
          {failure && <p role="alert" className="m-0 text-sm text-danger">{typeof failure === 'string' ? t(failure, { agent, package: plainText(failurePackage, 80) }) : refusalSentence(failure, SELF_UPDATE_OUTCOME)}</p>}
          {failure === 'self-update-err-npm-scripts' && <NpmFix pkg={failurePackage} allowed={failureAllowed} />}
          {updateId ? (
            <div className="grid gap-2">
              {lines.length > 0 && (
                <div className="grid gap-1">
                  <p className="m-0 text-xs text-muted">{t('self-update-log')}</p>
                  <pre className="self-update-log m-0 max-h-60 overflow-auto rounded border border-line p-2 text-xs" aria-live="polite">
                    {lines.map((l) => <span key={l.seq} className={`block whitespace-pre-wrap break-words${l.stderr ? ' text-muted' : ''}`}>{visible(l.text)}{l.cut && ` ${t('self-update-log-cut')}`}</span>)}
                  </pre>
                </div>
              )}
              {done ? (
                <div className="grid gap-2" data-done role="status">
                  <p className={`m-0 text-sm ${done.code ? 'text-danger' : ''}`}>{ended}</p>
                  {/* t-6694: only what a person can read: the updater's exit code. The node's `detail` words (`agents`, `interrupted`, `limit`,
                      `exit_status`) are internal: the sentence above already says each in words, so none is shown as a tag. */}
                  {done.code && done.exitCode !== 0 && <p className="m-0"><Tag mono>{t('self-update-exit', { code: done.exitCode })}</Tag></p>}
                </div>
              ) : <p className="m-0 text-sm" role="status">{t('self-update-working', { name: isolated(machine.name) })}</p>}
              <div className="flex justify-end"><Button data-keep onClick={onClose}>{t('self-update-close')}</Button></div>
            </div>
          ) : !plan ? (
            // A refused plan: nothing to sign, only Close.
            failure ? <div className="flex justify-end"><Button data-keep onClick={onClose}>{t('self-update-close')}</Button></div>
              : <p className="muted m-0 text-sm" role="status">{t('self-update-planning', { name: isolated(machine.name) })}</p>
          ) : (
            <>
              <KeyValue items={facts} />
              {running > 0 && !check && (
                <div className="grid gap-1">
                  <p className="m-0 text-sm">{t('self-update-running-agents', { count: running, agent })}</p>
                  <label className="flex items-center gap-2 text-sm">
                    <input type="checkbox" checked={allow} disabled={busy} onChange={(e) => setAllow(e.target.checked)} />
                    {t('self-update-allow-running')}
                  </label>
                </div>
              )}
              <div className="flex flex-wrap justify-end gap-2">
                <Button data-keep disabled={busy} onClick={onClose}>{t('self-update-not-now')}</Button>
                <Button variant="primary" disabled={busy} onClick={() => void run()}>
                  <Icon name="download" className="size-3.5" />{t(check ? 'self-update-run-check' : 'self-update-run-update')}
                </Button>
              </div>
            </>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** How a run ended, in words: the refusal or failure, or what was checked or updated (`agent` already made plain). */
export function selfUpdateEnded(done: SelfUpdateFinished, agent: string): string {
  const status = checkStatus(true, done.to, done);
  if (status === 'self-update-current' || status === 'self-update-available') {
    return t('self-update-done-check', { agent, version: plainText(done.to, 24) }) + ' ' + t(status, { version: done.latest ?? '' });
  }
  return done.code ? t(selfUpdateErrorKey(done.code, done.detail), { agent })
    : done.check ? t('self-update-done-check', { agent, version: plainText(done.to || done.from, 24) })
    : done.to && done.to === done.from ? t('self-update-done-same', { agent, version: plainText(done.to, 24) })
    : t('self-update-done', { agent, from: plainText(done.from, 24) || '—', to: plainText(done.to, 24) || '—' });
}

/** t-6307: what fixes an update npm would make without the program's install scripts. First the lasting fix (npm's allow-scripts,
 *  keeping what it lists; then Update here works), then the one-time update by hand. A command shows only for names a shell gets as
 *  they are. */
export function NpmFix({ pkg, allowed, wrap }: { pkg: string; allowed: string | undefined; wrap?: boolean }) {
  const allow = npmAllowCommand(pkg, allowed);
  const once = npmUpdateCommand(pkg);
  const name = plainText(pkg, 80);
  return (
    <div className="grid gap-2" data-npm-fix>
      <p className="m-0 text-sm">{t(allow ? 'self-update-npm-allow' : 'self-update-npm-allow-by-hand', { package: name })}</p>
      {allow && <CopyChip text={allow} oneLine={!wrap} />}
      {once && <p className="muted m-0 text-sm">{t('self-update-npm-once')}</p>}
      {once && <CopyChip text={once} oneLine={!wrap} />}
    </div>
  );
}
