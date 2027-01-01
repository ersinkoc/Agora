import { AnswerButton } from './AnswerButton';
import * as Dialog from './kit/Dialog';
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { getLanguage, t } from '../i18n';
import { errorText } from '../net/errorText';
import { visible } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import {
  DEFAULT_DAYS, DEFAULT_MAX_RUNNING, DEFAULT_QUOTA_PERCENT, DEFAULT_STARTS_PER_HOUR, MAX_DAYS, MAX_RUNNING_CAP, problemOf,
  STARTS_PER_HOUR_CAP, startGrantFailureKey, startGrantOffered, useStartGrantAccess, type InstalledKind, type StartGrantInForce,
  type StartGrantFailure, type StartGrantRequest, type Who,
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

/** Why a change did not happen: the window's own words for the refusals a person can act on, the shared words for the rest. A change
 *  whose answer was lost (F519016) may have been done: `what` it was says which. */
export function failureText(failure: StartGrantFailure, what: 'set' | 'end' | 'stop' = 'set'): string {
  if (typeof failure !== 'string' && failure.unanswered) return t(`start-grant-unanswered-${what}`);
  const { code, params } = typeof failure === 'string' ? { code: failure, params: undefined } : failure;
  const own = startGrantFailureKey(code);
  if (own) return t(own);
  const shown: Record<string, string> = {};
  for (const [k, v] of Object.entries(params ?? {})) if (typeof v === 'string') shown[k] = visible(v);
  return errorText(code, shown) ?? t('start-grant-failed');
}

/** While a card's permissions are not known, how long until they are read again by themselves: then every last one (F519016). */
export const START_GRANT_REREAD_MS = [5_000, 15_000, 60_000] as const;

/** The machine's permissions in force, read when the card shows (and again after a change); none where the window cannot ask.
 *  F519016: a read that failed leaves them not `known` (never "none"); they are read again once the window's link is live, and, while the
 *  card shows and they are not known, by themselves (START_GRANT_REREAD_MS: a machine that was busy answers later). */
export function useMachineStartGrants(m: MachineModel, linkLive = true): { grants: StartGrantInForce[]; known: boolean; reload: () => void } {
  const access = useStartGrantAccess();
  const offered = !!access && startGrantOffered(m);
  const [grants, setGrants] = useState<StartGrantInForce[]>([]);
  const [known, setKnown] = useState(true);
  const knownRef = useRef(true);
  const gen = useRef(0);
  const reload = useCallback(() => {
    const current = ++gen.current;
    const read = (g: StartGrantInForce[], ok: boolean) => { if (gen.current === current) { setGrants(g); setKnown(ok); knownRef.current = ok; } };
    if (!access || !offered) { read([], true); return; }
    access.list(m.id).then((g) => read(g, true), () => read([], false));
  }, [access, offered, m.id]);
  useEffect(() => {
    setGrants([]);
    reload();
    return () => { gen.current++; };
  }, [reload]);
  useEffect(() => {
    if (linkLive && !knownRef.current) reload();
  }, [linkLive]); // eslint-disable-line react-hooks/exhaustive-deps
  // One timer while not known: a read is harmless to repeat; it stops once one works, and with the card.
  useEffect(() => {
    if (known) return undefined;
    let n = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const next = () => {
      timer = setTimeout(() => { n += 1; reload(); next(); }, START_GRANT_REREAD_MS[Math.min(n, START_GRANT_REREAD_MS.length - 1)]);
    };
    next();
    return () => { if (timer !== undefined) clearTimeout(timer); };
  }, [known, reload]);
  return { grants, known, reload };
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
export function StartGrantLines({ m, grants, now, known = true }: { m: MachineModel; grants: readonly StartGrantInForce[]; now: number; known?: boolean }) {
  const access = useStartGrantAccess();
  if (access && !known && startGrantOffered(m)) {
    return <p className="m-0 flex items-center gap-1.5 text-xs text-muted" data-start-grant-unknown="">
      <Icon name="agents" className="size-3.5 shrink-0" />{t('start-grant-unknown')}
    </p>;
  }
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
          className="@container/grant fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(34rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <span aria-hidden className="kit-chip row-span-2 kit-tone-accent @max-[16.4rem]/grant:row-span-1"><Icon name="agents" /></span>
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
  const [failed, setFailed] = useState<StartGrantFailure>();
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const hasAccess = !!access;
  useEffect(() => {
    genRef.current += 1;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    return () => { genRef.current += 1; busyRef.current = false; };
  }, [ask.what, ask.machine.id, ask.projectId, hasAccess]);
  const project = projectName(ask.machine, ask.projectId, access);
  const machine = visible(ask.machine.name);
  const go = async () => {
    if (!access || busyRef.current) return;
    busyRef.current = true;
    const gen = genRef.current;
    setBusy(true);
    setFailed(undefined);
    try {
      const code = ask.what === 'end' ? await access.end(ask.machine.id, ask.projectId) : await access.stopStarted(ask.machine.id, ask.projectId);
      if (genRef.current !== gen) return;
      if (code === undefined) { onDone(); onClose(); } else { setFailed(code); if (typeof code !== 'string' && code.unanswered) onDone(); }
    } catch {
      if (genRef.current === gen) setFailed('hub.unreachable');
    } finally {
      if (genRef.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  return (
    <Shell data={`data-start-grant-${ask.what}`} busy={busy} onClose={onClose}
      title={t(ask.what === 'end' ? 'start-grant-end-title' : 'start-grant-stop-title', { project, machine })}>
      <div className="col-start-2 m-0 min-w-0 text-muted">
        <p className="m-0">{t(ask.what === 'end' ? 'start-grant-end-body' : 'start-grant-stop-body', { project, machine, count: ask.running })}</p>
        {failed && <p role="alert" className="m-0 mt-1 text-danger">{failureText(failed, ask.what)}</p>}
      </div>
      <div className="col-span-2 mt-4 dialog-actions flex flex-wrap justify-end gap-2">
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
  const initialProject = ask.projectId ? projects.find((p) => sameProject(p.projectId, ask.projectId!))?.projectId ?? ask.projectId : projects[0]?.projectId ?? '';
  const [projectId, setProjectId] = useState(initialProject);
  const project = projects.find((p) => sameProject(p.projectId, projectId));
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
  const [failed, setFailed] = useState<StartGrantFailure>();
  const live = useRef(true);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const hasAccess = !!access;
  useEffect(() => {
    live.current = true;
    genRef.current += 1;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    return () => { live.current = false; genRef.current += 1; busyRef.current = false; };
  }, [ask.machine.id, hasAccess]);
  useEffect(() => {
    if (!access) return;
    let cancelled = false;
    access.kinds(machine.id).then((k) => { if (!live.current || cancelled) return; setKinds(k); setChosen((c) => c ?? k.map((x) => x.kind)); }, () => { if (live.current && !cancelled) setKinds([]); });
    return () => { cancelled = true; };
  }, [access, machine.id]);
  // A new project picks its own folder there, unless the owner already chose folders for this one.
  const pick = (next: string) => {
    setProjectId(next);
    const p = projects.find((x) => sameProject(x.projectId, next));
    setFolders(p?.path ? [p.path] : []);
  };
  const request: StartGrantRequest = {
    nodeId: machine.id, projectId, who, kinds: chosen ?? [], folders, skipPermissions: skip,
    maxRunning: number(maxRunning, 0), startsPerHour: number(perHour, 0), quotaPercent: number(quota, 0), days: number(days, 0),
  };
  const problem = projectId ? problemOf(request) : 'folders';
  const go = async () => {
    if (!access || busyRef.current || problem) return;
    busyRef.current = true;
    const gen = genRef.current;
    setBusy(true);
    setFailed(undefined);
    try {
      const code = await access.set(request);
      if (genRef.current !== gen) return;
      if (code === undefined) { onDone(); onClose(); } else { setFailed(code); if (typeof code !== 'string' && code.unanswered) onDone(); }
    } catch {
      if (genRef.current === gen) setFailed('hub.unreachable');
    } finally {
      if (genRef.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  const toggle = <T,>(list: readonly T[], item: T, on: boolean): T[] => (on ? [...list.filter((x) => x !== item), item] : list.filter((x) => x !== item));
  const label = 'text-xs font-medium text-ink';
  const field = 'w-20';
  return (
    <Shell data="data-start-grant-dialog" busy={busy} onClose={onClose} title={t('start-grant-title', { machine: visible(machine.name) })}>
      <div className="col-start-2 m-0 grid min-w-0 gap-3 wrap-anywhere text-muted @max-[16.4rem]/grant:col-span-2">
        <p className="m-0">{t('start-grant-body')}</p>
        {projects.length > 1 && <label className="grid gap-1">
          <span className={label}>{t('start-grant-project')}</span>
          <select data-start-grant-first className="min-h-11 rounded-s border border-input-line bg-input px-2 text-sm" value={projectId} onChange={(e) => pick(e.target.value)} disabled={busy}>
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
            <button type="button" className="link text-xs @max-[16.4rem]/grant:flex-none" disabled={busy} onClick={() => setFolders(folders.filter((x) => x !== f))}>{t('start-grant-folder-remove')}</button>
          </span>)}
          <span className="text-xs">{t('start-grant-folders-below')}</span>
        </div>
        <div className="flex items-center justify-between gap-3">
          <span id={`${id}-skip`} className={label}>{t('start-grant-skip')}</span>
          <Toggle checked={skip} onChange={setSkip} labelledBy={`${id}-skip`} risk disabled={busy} />
        </div>
        <div className="grid grid-cols-[minmax(0,1fr)_auto] @max-[16.4rem]/grant:grid-cols-1 items-center gap-x-3 gap-y-2">
          <label htmlFor={`${id}-running`} className={`${label} @max-[16.4rem]/grant:text-balance`}>{t('start-grant-max-running', { max: MAX_RUNNING_CAP })}</label>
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
      <div className="col-span-2 mt-4 dialog-actions flex flex-wrap justify-end gap-2">
        <Button disabled={busy} onClick={onClose}>{t('start-grant-cancel')}</Button>
        <AnswerButton variant="primary" disabled={busy || !access || !!problem} onClick={() => void go()}>{t('start-grant-confirm')}</AnswerButton>
      </div>
    </Shell>
  );
}

type CoordinatorDraft = {
  machineName: string;
  folder: string;
  kind: string;
  kinds?: InstalledKind[];
  existing?: boolean;
  failure?: StartGrantFailure;
  saved?: boolean;
};

/** The Team preset signs one leader-only start grant on each selected machine. */
export function CoordinatorGrantDialog({ projectId, leader, machines, onClose, onDone }: {
  projectId: string; leader: string; machines: readonly MachineModel[]; onClose: () => void; onDone: () => void;
}) {
  const access = useStartGrantAccess();
  const hasAccess = !!access;
  const [drafts, setDrafts] = useState(new Map<string, CoordinatorDraft>());
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current += 1;
    busyRef.current = false;
    setBusy(false);
    setDrafts(new Map());
    return () => { genRef.current += 1; busyRef.current = false; };
  }, [projectId, hasAccess]);
  const supported = machines.filter(startGrantOffered);
  const waiting = [...drafts].filter(([, draft]) => !draft.saved);
  const shown = [
    ...machines.filter((m) => startGrantOffered(m) || drafts.has(m.id)),
    ...[...drafts].filter(([node]) => !machines.some((m) => m.id === node))
      .map(([id, draft]) => ({ id, name: draft.machineName, online: false })),
  ];
  const anySaved = [...drafts.values()].some((draft) => draft.saved);
  const matchesProject = (project: string) => project.toLowerCase() === projectId.toLowerCase();
  const hasGrant = (list: readonly StartGrantInForce[]) => list.some((grant) => matchesProject(grant.projectId));
  const foldersOn = (node: string) => access?.projects(node).filter((project) => project.path) ?? [];
  const ready = waiting.length > 0 && waiting.every(([node, draft]) => supported.some((m) => m.id === node)
    && draft.kinds?.some((k) => k.kind === draft.kind) && foldersOn(node).some((p) => p.path === draft.folder)
    && !draft.existing);

  const change = (node: string, patch: Partial<CoordinatorDraft>) => {
    setDrafts((old) => {
      const current = old.get(node);
      return current ? new Map(old).set(node, { ...current, ...patch }) : old;
    });
  };
  const select = async (node: string, machineName: string, on: boolean) => {
    if (!access || busyRef.current) return;
    const gen = genRef.current;
    if (!on) {
      setDrafts((old) => {
        const next = new Map(old);
        next.delete(node);
        return next;
      });
      return;
    }
    const ownFolders = foldersOn(node).filter((p) => matchesProject(p.projectId));
    const draft: CoordinatorDraft = { machineName, folder: ownFolders.length === 1 ? ownFolders[0]?.path ?? '' : '', kind: '' };
    setDrafts((old) => new Map(old).set(node, draft));
    let loaded: Partial<CoordinatorDraft>;
    try {
      const [kinds, grants] = await Promise.all([access.kinds(node), access.list(node)]);
      loaded = { kinds, existing: hasGrant(grants), kind: kinds.length === 1 ? kinds[0]?.kind ?? '' : '' };
    } catch {
      loaded = { failure: 'hub.unreachable' };
    }
    // A reply from a machine that has since been cleared or selected again belongs to the old selection.
    if (genRef.current !== gen) return;
    setDrafts((old) => old.get(node) === draft ? new Map(old).set(node, { ...draft, ...loaded }) : old);
  };

  const save = async () => {
    if (!access || busyRef.current || !ready) return;
    busyRef.current = true;
    const gen = genRef.current;
    setBusy(true);
    try {
      await Promise.all(waiting.map(async ([node, draft]) => {
        const request: StartGrantRequest = {
          nodeId: node, projectId, who: ['leader'], kinds: [draft.kind], folders: [draft.folder], skipPermissions: false,
          maxRunning: DEFAULT_MAX_RUNNING, startsPerHour: DEFAULT_STARTS_PER_HOUR, quotaPercent: DEFAULT_QUOTA_PERCENT, days: DEFAULT_DAYS,
        };
        if (problemOf(request)) { if (genRef.current === gen) change(node, { failure: 'protocol.invalid_message' }); return; }
        try {
          if (hasGrant(await access.list(node))) { if (genRef.current === gen) change(node, { existing: true, failure: undefined }); return; }
          const failure = await access.set(request);
          if (genRef.current === gen) change(node, { saved: !failure, failure });
        } catch {
          if (genRef.current === gen) change(node, { failure: 'hub.unreachable' });
        }
      }));
      if (genRef.current === gen) onDone();
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };

  return <Shell data="data-coordinator-grant" title={t('coordinator-grant-title', { agent: leader })} busy={busy} onClose={onClose}>
    <div className="col-start-2 grid min-w-0 gap-3 wrap-anywhere text-muted @max-[16.4rem]/grant:col-span-2">
      <p className="m-0">{t('coordinator-grant-role')}</p>
      <fieldset className="m-0 grid min-w-0 gap-3 border-0 p-0" disabled={busy}>
        <legend className="mb-1 text-xs font-medium text-ink">{t('coordinator-grant-machines')}</legend>
        {shown.map((machine, index) => {
          const draft = drafts.get(machine.id);
          const folders = [...new Set(foldersOn(machine.id).map((p) => p.path))];
          const canChoose = draft && !draft.existing && !draft.saved && !!draft.kinds?.length;
          return <div key={machine.id} className="grid min-w-0 gap-2">
            <label className="flex items-center gap-2 text-ink pointer-coarse:min-h-11">
              <input type="checkbox" {...(index === 0 ? { 'data-start-grant-first': '' } : {})} checked={!!draft} disabled={draft?.saved}
                onChange={(e) => { void select(machine.id, machine.name, e.target.checked); }} />
              {visible(machine.name)}
            </label>
            {draft && <div className="ms-5 grid min-w-0 gap-2">
              {draft.existing && <p className="m-0 text-xs">{t('coordinator-grant-existing')}{' '}
                <a className="link" href={`#/machines/${encodeURIComponent(machine.id)}`}>{t('coordinator-grant-open-machine')}</a>
              </p>}
              {draft.saved && <p role="status" className="m-0 text-xs">{t('coordinator-grant-saved', { path: visible(draft.folder) })}</p>}
              {!startGrantOffered(machine) && !draft.saved && <p className="m-0 text-xs">{t('machine-offline')}</p>}
              {draft.kinds?.length === 0 && !draft.existing && <p role="status" className="m-0 text-xs">{t('coordinator-grant-no-kinds')}</p>}
              {draft.failure && <p role="alert" className="m-0 text-xs text-danger">{failureText(draft.failure)}</p>}
              {!draft.existing && !draft.saved && !draft.kinds && !draft.failure && <p role="status" className="m-0 text-xs">{t('coordinator-grant-loading')}</p>}
              {canChoose && <div className="grid min-w-0 gap-2 sm:grid-cols-2">
                <label className="grid min-w-0 gap-1">
                  <span className="text-xs font-medium text-ink">{t('coordinator-grant-folder')}</span>
                  <select className="min-h-11 min-w-0 rounded-s border border-input-line bg-input px-2 text-sm" value={draft.folder}
                    onChange={(e) => change(machine.id, { folder: e.target.value })}>
                    <option value="">{t('coordinator-grant-choose')}</option>
                    {folders.map((path) => <option key={path} value={path}>{visible(path)}</option>)}
                  </select>
                </label>
                <label className="grid min-w-0 gap-1">
                  <span className="text-xs font-medium text-ink">{t('coordinator-grant-kind')}</span>
                  <select className="min-h-11 min-w-0 rounded-s border border-input-line bg-input px-2 text-sm" value={draft.kind}
                    onChange={(e) => change(machine.id, { kind: e.target.value })}>
                    <option value="">{t('coordinator-grant-choose')}</option>
                    {draft.kinds?.map((kind) => <option key={kind.kind} value={kind.kind}>{visible(kind.name)}</option>)}
                  </select>
                </label>
              </div>}
            </div>}
          </div>;
        })}
      </fieldset>
      <p className="m-0 text-xs">{t('coordinator-grant-limits', {
        days: DEFAULT_DAYS, agents: DEFAULT_MAX_RUNNING, limit: DEFAULT_STARTS_PER_HOUR, percent: DEFAULT_QUOTA_PERCENT,
      })}</p>
    </div>
    <div className="col-span-2 mt-4 dialog-actions flex flex-wrap justify-end gap-2">
      <Button disabled={busy} onClick={onClose}>{t(anySaved ? 'coordinator-grant-close' : 'start-grant-cancel')}</Button>
      <AnswerButton variant="primary" disabled={busy || !ready} onClick={() => { void save(); }}>{t('coordinator-grant-confirm')}</AnswerButton>
    </div>
  </Shell>;
}
