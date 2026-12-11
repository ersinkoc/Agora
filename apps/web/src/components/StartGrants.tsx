import * as Dialog from '@radix-ui/react-dialog';
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { getLanguage, t } from '../i18n';
import { errorText } from '../net/errorText';
import { visible } from '../net/hidden';
import {
  DEFAULT_DAYS, DEFAULT_MAX_RUNNING, DEFAULT_QUOTA_PERCENT, DEFAULT_STARTS_PER_HOUR, MAX_DAYS, MAX_RUNNING_CAP, problemOf,
  STARTS_PER_HOUR_CAP, startGrantFailureKey, startGrantOffered, useStartGrantAccess, type InstalledKind, type StartGrantInForce,
  type StartGrantRequest, type Who,
} from '../net/startGrant';
import type { MachineModel } from '../net/view';
import type { MenuItem } from '../layout/Menu';
import { Icon } from './Icon';
import { Button, Toggle } from './kit';

// ADR-0170 (t-5861 step 4): on the owner's machine card, the projects where agents may start agents there without asking (the owner's
// signed permission, kept and checked by that machine), the menu items that give, change and end it, and the one that stops what agents
// started. Offered only where the window can sign (the owner of the whole Agora, with this device's key) and only for a machine that keeps
// such permissions.

/** What the owner asked for on a card: give or change a permission, end one, or stop the agents agents started. */
export type StartGrantAsk =
  | { what: 'set'; machine: MachineModel; projectId?: string; current?: StartGrantInForce }
  | { what: 'end' | 'stop'; machine: MachineModel; projectId: string; running: number };

/** Why a change did not happen: the window's own words for the refusals a person can act on, the shared words for the rest. */
export function failureText(code: string): string {
  const own = startGrantFailureKey(code);
  return own ? t(own) : errorText(code) ?? t('start-grant-failed');
}

/** The machine's permissions in force, read when the card shows (and again after a change); none where the window cannot ask. */
export function useMachineStartGrants(m: MachineModel): { grants: StartGrantInForce[]; reload: () => void } {
  const access = useStartGrantAccess();
  const offered = !!access && startGrantOffered(m);
  const [grants, setGrants] = useState<StartGrantInForce[]>([]);
  const gen = useRef(0);
  const reload = useCallback(() => {
    if (!access || !offered) { setGrants([]); return; }
    const current = ++gen.current;
    access.list(m.id).then((g) => { if (gen.current === current) setGrants(g); }, () => { if (gen.current === current) setGrants([]); });
  }, [access, offered, m.id]);
  useEffect(() => { reload(); }, [reload]);
  return { grants, reload };
}

/** A project's name on the machine: the folder's last part as the window knows it, else its id. */
function projectName(m: MachineModel, projectId: string, access: ReturnType<typeof useStartGrantAccess>): string {
  const p = access?.projects(m.id).find((x) => x.projectId.toLowerCase() === projectId.toLowerCase());
  return visible(p?.name || projectId);
}

/** When a permission ends, as the card says it: the day ("Mon, Nov 20"), and the time too only within a day; never the time zone. */
export function untilText(atMs: number, now: number): string {
  const soon = atMs - now < 86_400_000;
  try {
    return new Intl.DateTimeFormat(getLanguage(), soon ? { weekday: 'short', hour: '2-digit', minute: '2-digit' }
      : { weekday: 'short', day: 'numeric', month: 'short' }).format(atMs);
  } catch {
    return new Date(atMs).toDateString();
  }
}

/** The card's lines: one per project where agents may start agents there now. */
export function StartGrantLines({ m, grants, now }: { m: MachineModel; grants: readonly StartGrantInForce[]; now: number }) {
  const access = useStartGrantAccess();
  if (!access || grants.length === 0) return null;
  return <>{grants.map((g) => (
    <p key={g.projectId} className="m-0 flex items-center gap-1.5 text-xs text-muted" data-start-grant={g.projectId}>
      <Icon name="agents" className="size-3.5 shrink-0" />
      {t('start-grant-line', { project: projectName(m, g.projectId, access), time: untilText(g.expiresAtMs, now), agents: g.running })}
    </p>))}</>;
}

/** The card's menu items for `m` (none where the window cannot change its permissions). */
export function startGrantItems(m: MachineModel, access: ReturnType<typeof useStartGrantAccess>, grants: readonly StartGrantInForce[],
  ask: (a: StartGrantAsk) => void): MenuItem[] {
  if (!access || !startGrantOffered(m)) return [];
  const items: MenuItem[] = [{ label: t('start-grant-menu-set'), run: () => ask({ what: 'set', machine: m }) }];
  for (const g of grants) {
    const project = projectName(m, g.projectId, access);
    items.push(
      { label: t('start-grant-menu-change', { project }), run: () => ask({ what: 'set', machine: m, projectId: g.projectId, current: g }) },
      { label: t('start-grant-menu-end', { project }), run: () => ask({ what: 'end', machine: m, projectId: g.projectId, running: g.running }) },
    );
    if (g.running > 0) {
      items.push({ label: t('start-grant-menu-stop', { project, count: g.running }),
        run: () => ask({ what: 'stop', machine: m, projectId: g.projectId, running: g.running }) });
    }
  }
  return items;
}

function Shell({ data, title, children, onClose, busy }: { data: string; title: string; children: ReactNode; onClose: () => void; busy: boolean }) {
  const content = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content ref={content} {...{ [data]: '' }} aria-describedby={undefined}
          onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.querySelector<HTMLElement>('[data-start-grant-first]')?.focus({ focusVisible: true } as FocusOptions); }}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(34rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <span aria-hidden className="kit-chip row-span-2 kit-tone-accent"><Icon name="agents" /></span>
          <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink">{title}</Dialog.Title>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** "Stop letting agents start agents" and "Stop the agents started by agents": a confirm, then the machine's answer. */
export function StartGrantConfirm({ ask, onClose, onDone }: { ask: Extract<StartGrantAsk, { what: 'end' | 'stop' }>; onClose: () => void; onDone: () => void }) {
  const access = useStartGrantAccess();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string>();
  const live = useRef(true);
  useEffect(() => () => { live.current = false; }, []);
  const project = projectName(ask.machine, ask.projectId, access);
  const machine = visible(ask.machine.name);
  const go = async () => {
    if (!access || busy) return;
    setBusy(true);
    setFailed(undefined);
    const code = ask.what === 'end' ? await access.end(ask.machine.id, ask.projectId) : await access.stopStarted(ask.machine.id, ask.projectId);
    if (!live.current) return;
    setBusy(false);
    if (code === undefined) { onDone(); onClose(); } else setFailed(code);
  };
  return (
    <Shell data={`data-start-grant-${ask.what}`} busy={busy} onClose={onClose}
      title={t(ask.what === 'end' ? 'start-grant-end-title' : 'start-grant-stop-title', { project, machine })}>
      <div className="col-start-2 m-0 min-w-0 text-muted">
        <p className="m-0">{t(ask.what === 'end' ? 'start-grant-end-body' : 'start-grant-stop-body', { project, machine, count: ask.running })}</p>
        {failed && <p role="alert" className="m-0 mt-1 text-danger">{failureText(failed)}</p>}
      </div>
      <div className="col-span-2 mt-4 flex flex-wrap justify-end gap-2">
        <Button data-start-grant-first disabled={busy} onClick={onClose}>{t('start-grant-cancel')}</Button>
        <Button variant={ask.what === 'stop' ? 'danger' : 'secondary'} disabled={busy || !access} onClick={() => void go()}>
          {t(ask.what === 'end' ? 'start-grant-end-confirm' : 'start-grant-stop-confirm')}
        </Button>
      </div>
    </Shell>
  );
}

const number = (v: string, fallback: number) => (/^\d{1,4}$/.test(v) ? Number(v) : fallback);

/** "Let agents start agents": the owner chooses the project, who, the kinds, the folders, whether they may act without asking, the
 * limits and how long, and this device signs it for that machine. */
export function StartGrantDialog({ ask, onClose, onDone }: { ask: Extract<StartGrantAsk, { what: 'set' }>; onClose: () => void; onDone: () => void }) {
  const access = useStartGrantAccess();
  const id = useId();
  const machine = ask.machine;
  const projects = access?.projects(machine.id) ?? [];
  const initial = ask.current;
  const [projectId, setProjectId] = useState(ask.projectId ?? projects[0]?.projectId ?? '');
  const project = projects.find((p) => p.projectId === projectId);
  const [who, setWho] = useState<Who[]>(initial ? (initial.who.filter((w) => w === 'any' || w === 'leader') as Who[]) : ['any', 'leader']);
  const [kinds, setKinds] = useState<InstalledKind[]>();
  const [chosen, setChosen] = useState<string[] | undefined>(initial?.kinds);
  const [folders, setFolders] = useState<string[]>(initial?.folders ?? (project?.path ? [project.path] : []));
  const [skip, setSkip] = useState(initial?.skipPermissions ?? true);
  const [maxRunning, setMaxRunning] = useState(String(initial?.maxRunning ?? DEFAULT_MAX_RUNNING));
  const [perHour, setPerHour] = useState(String(initial?.startsPerHour ?? DEFAULT_STARTS_PER_HOUR));
  const [quota, setQuota] = useState(String(initial?.quotaPercent ?? DEFAULT_QUOTA_PERCENT));
  const [days, setDays] = useState(String(DEFAULT_DAYS));
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string>();
  const live = useRef(true);
  useEffect(() => () => { live.current = false; }, []);
  useEffect(() => {
    if (!access) return;
    access.kinds(machine.id).then((k) => { if (!live.current) return; setKinds(k); setChosen((c) => c ?? k.map((x) => x.kind)); }, () => { if (live.current) setKinds([]); });
  }, [access, machine.id]);
  // A new project picks its own folder there, unless the owner already chose folders for this one.
  const pick = (next: string) => {
    setProjectId(next);
    const p = projects.find((x) => x.projectId === next);
    setFolders(p?.path ? [p.path] : []);
  };
  const request: StartGrantRequest = {
    nodeId: machine.id, projectId, who, kinds: chosen ?? [], folders, skipPermissions: skip,
    maxRunning: number(maxRunning, 0), startsPerHour: number(perHour, 0), quotaPercent: number(quota, 0), days: number(days, 0),
  };
  const problem = projectId ? problemOf(request) : 'folders';
  const go = async () => {
    if (!access || busy || problem) return;
    setBusy(true);
    setFailed(undefined);
    const code = await access.set(request);
    if (!live.current) return;
    setBusy(false);
    if (code === undefined) { onDone(); onClose(); } else setFailed(code);
  };
  const toggle = <T,>(list: readonly T[], item: T, on: boolean): T[] => (on ? [...list.filter((x) => x !== item), item] : list.filter((x) => x !== item));
  const label = 'text-xs font-medium text-ink';
  const field = 'w-20';
  return (
    <Shell data="data-start-grant-dialog" busy={busy} onClose={onClose} title={t('start-grant-title', { machine: visible(machine.name) })}>
      <div className="col-start-2 m-0 grid min-w-0 gap-3 text-muted">
        <p className="m-0">{t('start-grant-body')}</p>
        {projects.length > 1 && <label className="grid gap-1">
          <span className={label}>{t('start-grant-project')}</span>
          <select data-start-grant-first className="min-h-11 rounded-s border border-line bg-surface-1 px-2 text-sm" value={projectId} onChange={(e) => pick(e.target.value)} disabled={busy}>
            {projects.map((p) => <option key={p.projectId} value={p.projectId}>{visible(p.name)}</option>)}
          </select>
        </label>}
        {projects.length === 1 && <p className="m-0"><span className={label}>{t('start-grant-project')}</span> {visible(project?.name ?? projectId)}</p>}
        {projects.length === 0 && <p className="m-0" role="status">{t('start-grant-no-project')}</p>}
        <fieldset className="m-0 grid gap-1 border-0 p-0">
          <legend className={label}>{t('start-grant-who')}</legend>
          {(['leader', 'any'] as const).map((w) => <label key={w} className="flex items-center gap-2">
            <input type="checkbox" {...(projects.length <= 1 && w === 'leader' ? { 'data-start-grant-first': '' } : {})} checked={who.includes(w)}
              disabled={busy} onChange={(e) => setWho(toggle(who, w, e.target.checked))} />{t(`start-grant-who-${w}`)}
          </label>)}
        </fieldset>
        <fieldset className="m-0 grid gap-1 border-0 p-0">
          <legend className={label}>{t('start-grant-kinds')}</legend>
          {kinds === undefined && <span>{t('start-grant-kinds-reading')}</span>}
          {kinds?.map((k) => <label key={k.kind} className="flex items-center gap-2">
            <input type="checkbox" checked={!!chosen?.includes(k.kind)} disabled={busy} onChange={(e) => setChosen(toggle(chosen ?? [], k.kind, e.target.checked))} />
            {visible(k.name)}
          </label>)}
          <span className="text-xs">{t('start-grant-kinds-later')}</span>
        </fieldset>
        <div className="grid gap-1">
          <span className={label}>{t('start-grant-folders')}</span>
          {folders.map((f) => <span key={f} className="flex items-center gap-2">
            <code className="min-w-0 break-all">{visible(f)}</code>
            <button type="button" className="link text-xs" disabled={busy} onClick={() => setFolders(folders.filter((x) => x !== f))}>{t('start-grant-folder-remove')}</button>
          </span>)}
          <span className="text-xs">{t('start-grant-folders-below')}</span>
        </div>
        <div className="flex items-center justify-between gap-3">
          <span id={`${id}-skip`} className={label}>{t('start-grant-skip')}</span>
          <Toggle checked={skip} onChange={setSkip} labelledBy={`${id}-skip`} risk disabled={busy} />
        </div>
        <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2">
          <label htmlFor={`${id}-running`} className={label}>{t('start-grant-max-running', { max: MAX_RUNNING_CAP })}</label>
          <input id={`${id}-running`} className={field} inputMode="numeric" value={maxRunning} disabled={busy} onChange={(e) => setMaxRunning(e.target.value)} />
          <label htmlFor={`${id}-hour`} className={label}>{t('start-grant-per-hour', { max: STARTS_PER_HOUR_CAP })}</label>
          <input id={`${id}-hour`} className={field} inputMode="numeric" value={perHour} disabled={busy} onChange={(e) => setPerHour(e.target.value)} />
          <label htmlFor={`${id}-quota`} className={label}>{t('start-grant-quota')}</label>
          <input id={`${id}-quota`} className={field} inputMode="numeric" value={quota} disabled={busy} onChange={(e) => setQuota(e.target.value)} />
          <label htmlFor={`${id}-days`} className={label}>{t('start-grant-days', { max: MAX_DAYS })}</label>
          <input id={`${id}-days`} className={field} inputMode="numeric" value={days} disabled={busy} onChange={(e) => setDays(e.target.value)} />
        </div>
        {problem && projectId && <p className="m-0 text-xs" role="status">{t(`start-grant-problem-${problem}`)}</p>}
        {failed && <p role="alert" className="m-0 text-danger">{failureText(failed)}</p>}
      </div>
      <div className="col-span-2 mt-4 flex flex-wrap justify-end gap-2">
        <Button disabled={busy} onClick={onClose}>{t('start-grant-cancel')}</Button>
        <Button variant="primary" disabled={busy || !access || !!problem} onClick={() => void go()}>{t('start-grant-confirm')}</Button>
      </div>
    </Shell>
  );
}
